//! The egress gateway (README §14, ADR-0003): the **only** code in Kairo allowed to send data
//! off the machine.
//!
//! Every request:
//! 1. must go to an **allowlisted host over HTTPS** (port 443, no user-info, no redirects);
//! 2. has secrets (always) and personal data (by default) **redacted** from message text;
//! 3. is **re-scanned after redaction and refused** if a secret is still present (fail closed);
//! 4. is recorded in the **privacy ledger** (destination, bytes, redactions, purpose, chunk ids)
//!    before it is sent, whether or not it succeeds.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod nvidia;

use kairo_secrets::{Scanner, Sensitivity, mask};
use std::time::Duration;

/// Hosts Kairo may contact. Anything else is refused before a socket is opened.
pub const DEFAULT_ALLOWLIST: &[&str] = &["integrate.api.nvidia.com"];
const MAX_RESPONSE_BYTES: u64 = 4 << 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("blocked: {0}")]
    Blocked(String),
    #[error("network: {0}")]
    Network(String),
    #[error("the service answered {status}: {message}")]
    Status { status: u16, message: String },
    #[error("unexpected response: {0}")]
    Response(String),
}

/// One row of the privacy ledger (README §14.4). Never contains the content itself.
#[derive(Debug, Clone, PartialEq)]
pub struct LedgerEntry {
    pub channel: String,
    pub destination: String,
    pub bytes: usize,
    pub redactions: usize,
    pub purpose: String,
    pub chunk_ids: Vec<String>,
}

pub type Ledger = Box<dyn Fn(&LedgerEntry) -> Result<(), String> + Send + Sync>;

/// What is redacted before text leaves the machine. Secrets are always redacted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redaction {
    /// Secrets only (user opted in to sending personal data to this provider).
    SecretsOnly,
    /// Secrets and personal data (default).
    SecretsAndPersonal,
}

pub struct Gateway {
    allow: Vec<String>,
    agent: ureq::Agent,
    scanner: Scanner,
    ledger: Ledger,
    pub redaction: Redaction,
}

/// `https://host[:443]/path` → host, or why it is refused.
pub fn check_url(url: &str, allow: &[String]) -> Result<String, Error> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| Error::Blocked(format!("only https is allowed: {url}")))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err(Error::Blocked("credentials in URL".into()));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if port.is_some_and(|p| p != "443") {
        return Err(Error::Blocked(format!("port not allowed: {authority}")));
    }
    let host = host.to_ascii_lowercase();
    if !allow.iter().any(|a| a.eq_ignore_ascii_case(&host)) {
        return Err(Error::Blocked(format!("host not on the allowlist: {host}")));
    }
    Ok(host)
}

impl Gateway {
    pub fn new(allow: &[&str], scanner: Scanner, ledger: Ledger) -> Self {
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .https_only(true)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(180)))
            .user_agent("Kairo")
            .build();
        Self {
            allow: allow.iter().map(|s| s.to_ascii_lowercase()).collect(),
            agent: ureq::Agent::new_with_config(config),
            scanner,
            ledger,
            redaction: Redaction::SecretsAndPersonal,
        }
    }

    /// Redact text according to policy; returns the text and the number of redactions.
    pub fn redact(&self, text: &str) -> (String, usize) {
        let min = match self.redaction {
            Redaction::SecretsOnly => Sensitivity::Secret,
            Redaction::SecretsAndPersonal => Sensitivity::Personal,
        };
        let findings: Vec<_> = self
            .scanner
            .scan(text)
            .into_iter()
            .filter(|f| f.sensitivity >= min)
            .collect();
        (mask(text, &findings, min), findings.len())
    }

    /// POST a JSON body whose text fields were already passed through [`Gateway::redact`].
    /// `redactions` is the count from those calls (for the ledger).
    pub fn post_json(
        &self,
        url: &str,
        bearer: &str,
        body: &serde_json::Value,
        purpose: &str,
        chunk_ids: &[String],
        redactions: usize,
    ) -> Result<serde_json::Value, Error> {
        let host = check_url(url, &self.allow)?;
        let payload = serde_json::to_vec(body).map_err(|e| Error::Response(e.to_string()))?;
        // Fail closed: a secret must never leave, even if a caller forgot to redact.
        let text = String::from_utf8_lossy(&payload);
        if self
            .scanner
            .scan(&text)
            .iter()
            .any(|f| f.sensitivity == Sensitivity::Secret)
        {
            return Err(Error::Blocked(
                "a secret was found in the outgoing request".into(),
            ));
        }
        (self.ledger)(&LedgerEntry {
            channel: "cloud-llm".into(),
            destination: host,
            bytes: payload.len(),
            redactions,
            purpose: purpose.into(),
            chunk_ids: chunk_ids.to_vec(),
        })
        .map_err(|e| Error::Blocked(format!("privacy ledger unavailable: {e}")))?;

        let mut resp = self
            .agent
            .post(url)
            .header("Authorization", &format!("Bearer {bearer}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send(&payload[..])
            .map_err(|e| Error::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|e| Error::Network(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(Error::Status {
                status,
                message: short_error(&text),
            });
        }
        serde_json::from_str(&text).map_err(|e| Error::Response(e.to_string()))
    }
}

/// A short, human-readable error from a provider response body.
fn short_error(body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let msg = v["error"]["message"]
        .as_str()
        .or_else(|| v["detail"].as_str())
        .or_else(|| v["error"].as_str())
        .or_else(|| v["title"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| body.chars().take(200).collect());
    msg.chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn gateway(log: Arc<Mutex<Vec<LedgerEntry>>>) -> Gateway {
        Gateway::new(
            DEFAULT_ALLOWLIST,
            Scanner::builtin().unwrap(),
            Box::new(move |e| {
                log.lock().unwrap().push(e.clone());
                Ok(())
            }),
        )
    }

    #[test]
    fn only_allowlisted_https_hosts() {
        let allow = vec!["integrate.api.nvidia.com".to_string()];
        assert_eq!(
            check_url(
                "https://integrate.api.nvidia.com/v1/chat/completions",
                &allow
            )
            .unwrap(),
            "integrate.api.nvidia.com"
        );
        assert!(check_url("https://INTEGRATE.api.nvidia.com:443/x", &allow).is_ok());
        for bad in [
            "http://integrate.api.nvidia.com/v1",
            "https://integrate.api.nvidia.com:8443/v1",
            "https://evil.example/v1",
            "https://integrate.api.nvidia.com.evil.example/v1",
            "https://user@integrate.api.nvidia.com/v1",
            "https://evil.example@integrate.api.nvidia.com/v1",
        ] {
            assert!(check_url(bad, &allow).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn secrets_and_personal_data_are_redacted() {
        let g = gateway(Arc::default());
        let fake = "nvapi-FAKE0TEST0KEY0DO0NOT0USE0000000000";
        let (t, n) = g.redact(&format!("key {fake} mail someone@example.com"));
        assert!(
            !t.contains(fake) && !t.contains("someone@example.com"),
            "{t}"
        );
        assert_eq!(n, 2);
    }

    #[test]
    fn unredacted_secret_is_refused_before_ledger_or_network() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let g = gateway(log.clone());
        let body = serde_json::json!({"messages": [{"content": "nvapi-FAKE0TEST0KEY0DO0NOT0USE0000000000"}]});
        let r = g.post_json(
            "https://integrate.api.nvidia.com/v1/chat/completions",
            "x",
            &body,
            "test",
            &[],
            0,
        );
        assert!(matches!(r, Err(Error::Blocked(_))), "{r:?}");
        assert!(log.lock().unwrap().is_empty());
        // Disallowed host: refused, nothing logged, nothing sent.
        let r = g.post_json(
            "https://evil.example/x",
            "x",
            &serde_json::json!({}),
            "t",
            &[],
            0,
        );
        assert!(matches!(r, Err(Error::Blocked(_))));
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn ledger_failure_blocks_the_request() {
        let g = Gateway::new(
            DEFAULT_ALLOWLIST,
            Scanner::builtin().unwrap(),
            Box::new(|_| Err("disk full".into())),
        );
        let r = g.post_json(
            "https://integrate.api.nvidia.com/v1/chat/completions",
            "x",
            &serde_json::json!({"messages": []}),
            "t",
            &[],
            0,
        );
        assert!(matches!(r, Err(Error::Blocked(m)) if m.contains("ledger")));
    }

    #[test]
    fn provider_errors_are_short_and_readable() {
        assert_eq!(short_error(r#"{"error":{"message":"bad key"}}"#), "bad key");
        assert_eq!(short_error(r#"{"detail":"rate limited"}"#), "rate limited");
        assert_eq!(short_error("plain"), "plain");
    }
}
