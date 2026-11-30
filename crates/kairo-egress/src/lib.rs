//! The egress gateway (README §14, ADR-0003): the **only** code in Kairo allowed to send data
//! off the machine.
//!
//! Every request:
//! 1. must go to an **allowlisted host over HTTPS** (port 443, no user-info, no redirects);
//! 2. has secrets (always) and personal data (by default) **redacted** from message text;
//! 3. is **re-scanned after redaction and refused** if a secret is still present (fail closed);
//! 4. is recorded in the **privacy ledger** (destination, bytes, redactions, purpose, chunk ids)
//!    before it is sent, whether or not it succeeds;
//! 5. is refused outright while **Offline mode** is on (README §13.2): no socket is opened.
//!
//! Downloads (models, updates) follow redirects only to hosts on their own allowlist, re-checked
//! at every hop, and are verified against a pinned SHA-256 before they are kept.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod nvidia;
pub mod providers;

use kairo_secrets::{Scanner, Sensitivity, mask};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

/// Hosts Kairo may contact. Anything else is refused before a socket is opened.
pub const DEFAULT_ALLOWLIST: &[&str] = &["integrate.api.nvidia.com"];
/// Model downloads: Hugging Face and its CDN (files redirect to `*.hf.co`). An entry starting
/// with `.` matches that domain's subdomains only.
pub const MODEL_ALLOWLIST: &[&str] = &["huggingface.co", ".hf.co"];
/// Update manifests and installers (GitHub Releases and its asset CDN).
pub const UPDATE_ALLOWLIST: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_RESPONSE_BYTES: u64 = 4 << 20;
const MAX_REDIRECTS: usize = 5;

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
    #[error("Offline mode is on: Kairo makes no network connections")]
    Offline,
    #[error("download failed its SHA-256 check (expected {want}, got {got}); the file was deleted")]
    Hash { want: String, got: String },
    #[error("file: {0}")]
    Io(String),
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
    /// No overall deadline (a 2 GB model takes minutes); connect and first byte still time out.
    download_agent: ureq::Agent,
    offline: bool,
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
    let allowed = allow.iter().any(|a| {
        let a = a.to_ascii_lowercase();
        match a.strip_prefix('.') {
            // ".hf.co" matches "cdn.hf.co", never "hf.co.evil.example" or "evilhf.co".
            Some(domain) => host.ends_with(&a) && host.len() > domain.len() + 1,
            None => a == host,
        }
    });
    if !allowed || host.is_empty() {
        return Err(Error::Blocked(format!("host not on the allowlist: {host}")));
    }
    Ok(host)
}

/// The absolute URL a `Location` header points to, relative to `base`.
pub fn resolve_location(base: &str, location: &str) -> String {
    let location = location.trim();
    if location.contains("://") {
        return location.to_string();
    }
    if let Some(rest) = location.strip_prefix("//") {
        return format!("https://{rest}");
    }
    let (scheme_host, path) = match base.find("://").map(|i| i + 3) {
        Some(start) => match base[start..].find('/') {
            Some(slash) => base.split_at(start + slash),
            None => (base, "/"),
        },
        None => (base, "/"),
    };
    if location.starts_with('/') {
        return format!("{scheme_host}{location}");
    }
    let path = path.split(['?', '#']).next().unwrap_or("/");
    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    format!("{scheme_host}{dir}{location}")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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
        let download = ureq::Agent::config_builder()
            .max_redirects(0)
            .https_only(true)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .user_agent("Kairo")
            .build();
        Self {
            allow: allow.iter().map(|s| s.to_ascii_lowercase()).collect(),
            agent: ureq::Agent::new_with_config(config),
            download_agent: ureq::Agent::new_with_config(download),
            offline: false,
            scanner,
            ledger,
            redaction: Redaction::SecretsAndPersonal,
        }
    }

    /// Offline mode: every request is refused before the allowlist, the ledger or a socket.
    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    fn record(&self, channel: &str, host: &str, bytes: usize, purpose: &str) -> Result<(), Error> {
        (self.ledger)(&LedgerEntry {
            channel: channel.into(),
            destination: host.into(),
            bytes,
            redactions: 0,
            purpose: purpose.into(),
            chunk_ids: Vec::new(),
        })
        .map_err(|e| Error::Blocked(format!("privacy ledger unavailable: {e}")))
    }

    /// GET with redirects followed by hand: every hop must pass the allowlist and is
    /// recorded in the ledger before it is sent. Returns the final response.
    fn get_following(
        &self,
        agent: &ureq::Agent,
        url: &str,
        channel: &str,
        purpose: &str,
        range_from: u64,
    ) -> Result<ureq::http::Response<ureq::Body>, Error> {
        if self.offline {
            return Err(Error::Offline);
        }
        let mut url = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            let host = check_url(&url, &self.allow)?;
            self.record(channel, &host, url.len(), purpose)?;
            let mut req = agent.get(&url);
            if range_from > 0 {
                req = req.header("Range", &format!("bytes={range_from}-"));
            }
            let resp = req.call().map_err(|e| Error::Network(e.to_string()))?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let loc = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| Error::Response("redirect without a location".into()))?;
                url = resolve_location(&url, loc);
                continue;
            }
            return Ok(resp);
        }
        Err(Error::Blocked("too many redirects".into()))
    }

    /// GET a small JSON document (e.g. an update manifest).
    pub fn get_json(
        &self,
        url: &str,
        channel: &str,
        purpose: &str,
    ) -> Result<serde_json::Value, Error> {
        let mut resp = self.get_following(&self.agent, url, channel, purpose, 0)?;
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

    /// Download `url` to `dest`, resuming a previous `dest.part`, refusing more than
    /// `max_bytes`, and keeping the file only if its SHA-256 is `sha256` (hex). `None` is only
    /// for files the caller verifies another way before using them (signed updates).
    /// `on_progress` gets (bytes so far, max_bytes).
    #[allow(clippy::too_many_arguments)]
    pub fn download(
        &self,
        url: &str,
        dest: &Path,
        sha256: Option<&str>,
        max_bytes: u64,
        channel: &str,
        purpose: &str,
        on_progress: &mut dyn FnMut(u64, u64),
    ) -> Result<(), Error> {
        if self.offline {
            return Err(Error::Offline);
        }
        let io = |e: std::io::Error| Error::Io(e.to_string());
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let part = dest.with_extension(match dest.extension() {
            Some(e) => format!("{}.part", e.to_string_lossy()),
            None => "part".into(),
        });
        // Resume: hash what we already have, then ask for the rest.
        let mut hasher = Sha256::new();
        let mut have = 0u64;
        if let Ok(mut f) = std::fs::File::open(&part) {
            let len = f.metadata().map_err(io)?.len();
            if len > 0 && len < max_bytes {
                let mut buf = vec![0u8; 1 << 20];
                loop {
                    let n = f.read(&mut buf).map_err(io)?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                }
                have = len;
            }
        }
        let mut resp = self.get_following(&self.download_agent, url, channel, purpose, have)?;
        let status = resp.status().as_u16();
        let mut file = match status {
            206 if have > 0 => std::fs::OpenOptions::new()
                .append(true)
                .open(&part)
                .map_err(io)?,
            200 => {
                // Server ignored the range (or nothing to resume): start over.
                hasher = Sha256::new();
                have = 0;
                std::fs::File::create(&part).map_err(io)?
            }
            _ => {
                return Err(Error::Status {
                    status,
                    message: "download refused".into(),
                });
            }
        };
        let mut reader = resp
            .body_mut()
            .with_config()
            .limit(max_bytes.saturating_sub(have) + 1)
            .reader();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| Error::Network(e.to_string()))?;
            if n == 0 {
                break;
            }
            have += n as u64;
            if have > max_bytes {
                drop(file);
                let _ = std::fs::remove_file(&part);
                return Err(Error::Response(format!(
                    "download is larger than expected ({max_bytes} bytes); deleted"
                )));
            }
            file.write_all(&buf[..n]).map_err(io)?;
            hasher.update(&buf[..n]);
            on_progress(have, max_bytes);
        }
        file.sync_all().map_err(io)?;
        drop(file);
        let got = hex(&hasher.finalize());
        if let Some(want) = sha256 {
            if !got.eq_ignore_ascii_case(want) {
                let _ = std::fs::remove_file(&part);
                return Err(Error::Hash {
                    want: want.to_string(),
                    got,
                });
            }
        }
        std::fs::rename(&part, dest).map_err(io)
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
        let auth = format!("Bearer {bearer}");
        self.post_json_with(
            url,
            &[("Authorization", auth.as_str())],
            body,
            purpose,
            chunk_ids,
            redactions,
        )
    }

    /// [`Gateway::post_json`] with the provider's own headers (e.g. `x-api-key`). Header
    /// values are never logged or put in the ledger.
    pub fn post_json_with(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &serde_json::Value,
        purpose: &str,
        chunk_ids: &[String],
        redactions: usize,
    ) -> Result<serde_json::Value, Error> {
        self.post_inner(
            "cloud-llm",
            url,
            headers,
            body,
            purpose,
            chunk_ids,
            redactions,
        )
    }

    /// POST a usage report (counts only, no file content): same checks, its own ledger
    /// channel so the privacy page tells it apart from cloud answers.
    pub fn post_report(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &serde_json::Value,
        purpose: &str,
    ) -> Result<serde_json::Value, Error> {
        self.post_inner("usage-report", url, headers, body, purpose, &[], 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn post_inner(
        &self,
        channel: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &serde_json::Value,
        purpose: &str,
        chunk_ids: &[String],
        redactions: usize,
    ) -> Result<serde_json::Value, Error> {
        if self.offline {
            return Err(Error::Offline);
        }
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
            channel: channel.into(),
            destination: host,
            bytes: payload.len(),
            redactions,
            purpose: purpose.into(),
            chunk_ids: chunk_ids.to_vec(),
        })
        .map_err(|e| Error::Blocked(format!("privacy ledger unavailable: {e}")))?;

        let mut req = self
            .agent
            .post(url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let mut resp = req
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
    fn suffix_entries_match_subdomains_only() {
        let allow: Vec<String> = MODEL_ALLOWLIST.iter().map(|s| s.to_string()).collect();
        for ok in [
            "https://huggingface.co/x/resolve/abc/model.onnx",
            "https://cas-bridge.xethub.hf.co/xet-bridge-us/abc",
            "https://cdn-lfs-us-1.hf.co/repos/x",
        ] {
            assert!(check_url(ok, &allow).is_ok(), "{ok}");
        }
        for bad in [
            "https://hf.co/x",
            "https://evilhf.co/x",
            "https://hf.co.evil.example/x",
            "https://huggingface.co.evil.example/x",
            "https://.hf.co/x",
            "http://cdn-lfs.hf.co/x",
        ] {
            assert!(check_url(bad, &allow).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn redirect_locations_resolve() {
        let base = "https://huggingface.co/org/repo/resolve/rev/onnx/model.onnx?download=1";
        assert_eq!(
            resolve_location(base, "https://cdn-lfs.hf.co/a?b=c"),
            "https://cdn-lfs.hf.co/a?b=c"
        );
        assert_eq!(
            resolve_location(base, "/api/resolve-cache/x"),
            "https://huggingface.co/api/resolve-cache/x"
        );
        assert_eq!(
            resolve_location(base, "other.onnx"),
            "https://huggingface.co/org/repo/resolve/rev/onnx/other.onnx"
        );
        assert_eq!(
            resolve_location(base, "//evil.example/x"),
            "https://evil.example/x"
        );
        // A redirect to a non-allowlisted host is then refused by check_url at the next hop.
        let allow: Vec<String> = MODEL_ALLOWLIST.iter().map(|s| s.to_string()).collect();
        assert!(check_url(&resolve_location(base, "//evil.example/x"), &allow).is_err());
        assert!(check_url(&resolve_location(base, "http://cdn-lfs.hf.co/x"), &allow).is_err());
    }

    #[test]
    fn offline_mode_blocks_everything_before_the_ledger() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut g = gateway(log.clone());
        g.set_offline(true);
        let r = g.post_json(
            "https://integrate.api.nvidia.com/v1/chat/completions",
            "x",
            &serde_json::json!({}),
            "t",
            &[],
            0,
        );
        assert!(matches!(r, Err(Error::Offline)), "{r:?}");
        assert!(matches!(
            g.get_json("https://integrate.api.nvidia.com/x", "update", "t"),
            Err(Error::Offline)
        ));
        let dir = std::env::temp_dir().join(format!("kairo-egress-off-{}", std::process::id()));
        let r = g.download(
            "https://integrate.api.nvidia.com/x",
            &dir.join("f.bin"),
            Some("00"),
            10,
            "download",
            "t",
            &mut |_, _| {},
        );
        assert!(matches!(r, Err(Error::Offline)));
        assert!(!dir.exists(), "nothing written while offline");
        assert!(log.lock().unwrap().is_empty(), "nothing recorded or sent");
    }

    #[test]
    fn provider_errors_are_short_and_readable() {
        assert_eq!(short_error(r#"{"error":{"message":"bad key"}}"#), "bad key");
        assert_eq!(short_error(r#"{"detail":"rate limited"}"#), "rate limited");
        assert_eq!(short_error("plain"), "plain");
    }
}
