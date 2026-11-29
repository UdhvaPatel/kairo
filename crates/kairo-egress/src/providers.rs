//! Cloud AI providers the user can bring their own key for (Settings → Cloud AI).
//!
//! Every provider goes through the same [`Gateway`]: its single host is the only allowlist
//! entry for the request, message text is redacted first, the request is refused if a secret
//! survives, the privacy ledger is written before sending, and Offline mode blocks it. The key
//! only ever travels in a header and is never logged.
//!
//! Most providers speak the OpenAI-compatible chat-completions shape; Anthropic uses its own
//! Messages API.

use crate::nvidia::{Message, Reply};
use crate::{Error, Gateway};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Api {
    /// `POST …/chat/completions`, `Authorization: Bearer`.
    OpenAi,
    /// `POST /v1/messages`, `x-api-key` + `anthropic-version`.
    Anthropic,
}

#[derive(Debug, Clone, Copy)]
pub struct Provider {
    /// Stable id: used in settings and as the key's storage name (`<id>-api-key`).
    pub id: &'static str,
    pub name: &'static str,
    /// The only host this provider's requests may go to.
    pub host: &'static str,
    pub url: &'static str,
    pub api: Api,
    /// Model used when the user hasn't chosen one (editable in Settings).
    pub default_model: &'static str,
    /// Keys from this provider start with this (checked before saving), if it has a fixed
    /// prefix.
    pub key_prefix: Option<&'static str>,
    /// Where the user creates a key (shown as text, never opened by the app).
    pub key_page: &'static str,
    /// Send `temperature` (some providers' newer models reject it).
    pub temperature: bool,
    /// Name of the output-length field (`max_tokens` or `max_completion_tokens`).
    pub max_field: &'static str,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "nvidia",
        name: "NVIDIA",
        host: "integrate.api.nvidia.com",
        url: "https://integrate.api.nvidia.com/v1/chat/completions",
        api: Api::OpenAi,
        default_model: crate::nvidia::DEFAULT_MODEL,
        key_prefix: Some("nvapi-"),
        key_page: "build.nvidia.com",
        temperature: true,
        max_field: "max_tokens",
    },
    Provider {
        id: "anthropic",
        name: "Anthropic (Claude)",
        host: "api.anthropic.com",
        url: "https://api.anthropic.com/v1/messages",
        api: Api::Anthropic,
        default_model: "claude-opus-5-5",
        key_prefix: Some("sk-ant-"),
        key_page: "platform.claude.com",
        temperature: false,
        max_field: "max_tokens",
    },
    Provider {
        id: "openai",
        name: "OpenAI",
        host: "api.openai.com",
        url: "https://api.openai.com/v1/chat/completions",
        api: Api::OpenAi,
        default_model: "gpt-4.1-mini",
        key_prefix: Some("sk-"),
        key_page: "platform.openai.com/api-keys",
        temperature: false,
        max_field: "max_completion_tokens",
    },
    Provider {
        id: "gemini",
        name: "Google Gemini",
        host: "generativelanguage.googleapis.com",
        url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        api: Api::OpenAi,
        default_model: "gemini-2.5-flash",
        key_prefix: None,
        key_page: "aistudio.google.com/apikey",
        temperature: true,
        max_field: "max_tokens",
    },
    Provider {
        id: "mistral",
        name: "Mistral",
        host: "api.mistral.ai",
        url: "https://api.mistral.ai/v1/chat/completions",
        api: Api::OpenAi,
        default_model: "mistral-small-latest",
        key_prefix: None,
        key_page: "console.mistral.ai/api-keys",
        temperature: true,
        max_field: "max_tokens",
    },
    Provider {
        id: "groq",
        name: "Groq",
        host: "api.groq.com",
        url: "https://api.groq.com/openai/v1/chat/completions",
        api: Api::OpenAi,
        default_model: "llama-3.3-70b-versatile",
        key_prefix: Some("gsk_"),
        key_page: "console.groq.com/keys",
        temperature: true,
        max_field: "max_tokens",
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        host: "openrouter.ai",
        url: "https://openrouter.ai/api/v1/chat/completions",
        api: Api::OpenAi,
        default_model: "meta-llama/llama-3.3-70b-instruct",
        key_prefix: Some("sk-or-"),
        key_page: "openrouter.ai/keys",
        temperature: true,
        max_field: "max_tokens",
    },
];

/// Anthropic Messages API version sent with every request.
pub const ANTHROPIC_VERSION: &str = "2026-10-21";

pub fn find(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

impl Provider {
    /// Storage name of this provider's key in the DPAPI secret store.
    pub fn key_name(&self) -> String {
        format!("{}-api-key", self.id)
    }

    /// Check a key's shape before storing it (the provider rejects a wrong key on first use).
    pub fn check_key(&self, key: &str) -> Result<(), String> {
        let ok_chars = key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !(16..=300).contains(&key.len()) || !ok_chars {
            return Err(format!("That doesn't look like a {} API key.", self.name));
        }
        if let Some(prefix) = self.key_prefix
            && !key.starts_with(prefix)
        {
            return Err(format!(
                "That doesn't look like a {} API key (it starts with \"{prefix}\").",
                self.name
            ));
        }
        Ok(())
    }
}

/// A model name the user typed: short, no spaces or control characters.
pub fn check_model(model: &str) -> Result<(), String> {
    let ok = !model.is_empty()
        && model.len() <= 120
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/' | '@'));
    if ok {
        Ok(())
    } else {
        Err("Model names use letters, digits and - _ . : / @ only.".into())
    }
}

/// Request body after redaction, plus the redaction count.
pub fn build_body(
    gw: &Gateway,
    p: &Provider,
    model: &str,
    messages: &[Message],
    max_tokens: u32,
    temperature: f32,
) -> (serde_json::Value, usize) {
    let mut redactions = 0;
    let mut redact = |t: &str| {
        let (text, n) = gw.redact(t);
        redactions += n;
        text
    };
    let body = match p.api {
        Api::OpenAi => {
            let msgs: Vec<serde_json::Value> = messages
                .iter()
                .map(|m| serde_json::json!({ "role": m.role, "content": redact(&m.content) }))
                .collect();
            let mut b = serde_json::json!({ "model": model, "messages": msgs, "stream": false });
            b[p.max_field] = max_tokens.into();
            if p.temperature {
                b["temperature"] = temperature.into();
            }
            b
        }
        Api::Anthropic => {
            let system: Vec<String> = messages
                .iter()
                .filter(|m| m.role == "system")
                .map(|m| redact(&m.content))
                .collect();
            let msgs: Vec<serde_json::Value> = messages
                .iter()
                .filter(|m| m.role != "system")
                .map(|m| serde_json::json!({ "role": m.role, "content": redact(&m.content) }))
                .collect();
            // API version 2026-10-21 rejects sampling parameters; thinking runs adaptively by
            // default and counts toward max_tokens, so leave room for it. On a policy
            // decline the API retries on a fallback model inside the same call.
            let mut b = serde_json::json!({
                "model": model,
                "max_tokens": max_tokens.max(16_000),
                "messages": msgs,
                "fallbacks": "default",
            });
            if !system.is_empty() {
                b["system"] = system.join("\n\n").into();
            }
            b
        }
    };
    (body, redactions)
}

/// Text, prompt tokens, completion tokens and finish reason from a provider reply.
pub fn parse_reply(
    p: &Provider,
    v: &serde_json::Value,
) -> Result<(String, u64, u64, String), Error> {
    match p.api {
        Api::OpenAi => crate::nvidia::parse_reply(v),
        Api::Anthropic => {
            let stop = v["stop_reason"].as_str().unwrap_or("end_turn").to_string();
            if stop == "refusal" {
                return Err(Error::Response(
                    "Claude declined to answer this question".into(),
                ));
            }
            let text: String = v["content"]
                .as_array()
                .ok_or_else(|| Error::Response("no content".into()))?
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("");
            if text.trim().is_empty() {
                return Err(Error::Response("the reply had no text".into()));
            }
            Ok((
                text,
                v["usage"]["input_tokens"].as_u64().unwrap_or(0),
                v["usage"]["output_tokens"].as_u64().unwrap_or(0),
                stop,
            ))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn chat(
    gw: &Gateway,
    p: &Provider,
    api_key: &str,
    model: &str,
    messages: &[Message],
    max_tokens: u32,
    temperature: f32,
    purpose: &str,
    chunk_ids: &[String],
) -> Result<Reply, Error> {
    let (body, redactions) = build_body(gw, p, model, messages, max_tokens, temperature);
    let result = match p.api {
        Api::OpenAi => gw.post_json(p.url, api_key, &body, purpose, chunk_ids, redactions),
        Api::Anthropic => gw.post_json_with(
            p.url,
            &[
                ("x-api-key", api_key),
                ("anthropic-version", ANTHROPIC_VERSION),
                ("anthropic-beta", "server-side-fallback-2026-07-01"),
            ],
            &body,
            purpose,
            chunk_ids,
            redactions,
        ),
    };
    let v = result.map_err(|e| match e {
        Error::Status { status: 401, .. } | Error::Status { status: 403, .. } => {
            Error::Blocked(format!(
                "{} rejected the API key. Check it in Settings → Cloud AI.",
                p.name
            ))
        }
        Error::Status {
            status: 404,
            message,
        } => Error::Blocked(format!(
            "{} doesn't know that model ({message}). Pick another in Settings → Cloud AI.",
            p.name
        )),
        other => other,
    })?;
    let (text, prompt_tokens, completion_tokens, finish) = parse_reply(p, &v)?;
    Ok(Reply {
        text,
        prompt_tokens,
        completion_tokens,
        finish,
        redactions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_secrets::Scanner;

    fn gw(p: &Provider) -> Gateway {
        Gateway::new(&[p.host], Scanner::builtin().unwrap(), Box::new(|_| Ok(())))
    }

    fn msgs() -> Vec<Message> {
        vec![
            Message {
                role: "system".into(),
                content: "Answer from the sources.".into(),
            },
            Message {
                role: "user".into(),
                content:
                    "Call 9876543210 about NVIDIA_API_KEY=nvapi-FAKE0TEST0KEY0DO0NOT0USE0000000000"
                        .into(),
            },
        ]
    }

    #[test]
    fn ids_are_unique_and_hosts_https() {
        let mut ids: Vec<&str> = PROVIDERS.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PROVIDERS.len());
        for p in PROVIDERS {
            let allow = vec![p.host.to_string()];
            assert_eq!(crate::check_url(p.url, &allow).unwrap(), p.host, "{}", p.id);
            check_model(p.default_model).unwrap();
        }
        assert_eq!(find("nvidia").unwrap().key_name(), crate::nvidia::KEY_NAME);
    }

    #[test]
    fn openai_body_is_redacted_and_shaped() {
        let p = find("openai").unwrap();
        let (b, n) = build_body(&gw(p), p, "m", &msgs(), 300, 0.1);
        let s = b.to_string();
        assert!(
            !s.contains("9876543210") && !s.contains("nvapi-FAKE"),
            "{s}"
        );
        assert_eq!(n, 2);
        assert_eq!(b["max_completion_tokens"], 300);
        assert!(b.get("temperature").is_none() && b.get("max_tokens").is_none());
        assert_eq!(b["messages"][0]["role"], "system");
        let g = find("groq").unwrap();
        let (b, _) = build_body(&gw(g), g, "m", &msgs(), 300, 0.1);
        assert_eq!(b["max_tokens"], 300);
        assert!(b["temperature"].is_number());
    }

    #[test]
    fn anthropic_body_and_reply() {
        let p = find("anthropic").unwrap();
        let (b, n) = build_body(&gw(p), p, p.default_model, &msgs(), 512, 0.1);
        assert_eq!(n, 2);
        assert_eq!(b["system"], "Answer from the sources.");
        assert_eq!(b["messages"].as_array().unwrap().len(), 1);
        assert_eq!(b["messages"][0]["role"], "user");
        assert!(
            b.get("temperature").is_none(),
            "sampling params are rejected"
        );
        assert!(b["max_tokens"].as_u64().unwrap() >= 16_000);
        let reply = serde_json::json!({
            "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": "Hi [1]"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 12, "output_tokens": 3}
        });
        assert_eq!(
            parse_reply(p, &reply).unwrap(),
            ("Hi [1]".into(), 12, 3, "end_turn".into())
        );
        let refusal = serde_json::json!({"content": [], "stop_reason": "refusal"});
        assert!(parse_reply(p, &refusal).is_err());
    }

    #[test]
    fn key_and_model_checks() {
        let n = find("nvidia").unwrap();
        assert!(n.check_key("nvapi-abcdefghijklmnop1234").is_ok());
        assert!(n.check_key("sk-abcdefghijklmnop1234").is_err());
        assert!(n.check_key("nvapi-short").is_err());
        let m = find("mistral").unwrap();
        assert!(m.check_key("abcdefghijklmnopqrstuvwxyz123456").is_ok());
        assert!(m.check_key("has space in the key 12345").is_err());
        assert!(check_model("meta/llama-3.3-70b-instruct").is_ok());
        assert!(check_model("bad model").is_err());
        assert!(check_model("").is_err());
    }

    #[test]
    fn offline_and_allowlist_hold_for_every_provider() {
        for p in PROVIDERS {
            let mut g = gw(p);
            g.set_offline(true);
            let r = chat(&g, p, "k", "m", &msgs(), 10, 0.1, "test", &[]);
            assert!(matches!(r, Err(Error::Offline)), "{}", p.id);
        }
        // A gateway built for one provider refuses another provider's host.
        let a = find("anthropic").unwrap();
        let o = find("openai").unwrap();
        let r = chat(&gw(a), o, "k", "m", &msgs(), 10, 0.1, "test", &[]);
        assert!(matches!(r, Err(Error::Blocked(_))), "{r:?}");
    }
}
