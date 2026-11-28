//! NVIDIA API catalog (build.nvidia.com), OpenAI-compatible chat completions. Bring your own
//! key: it is stored DPAPI-wrapped by `kairo-keys` and only ever placed in the
//! `Authorization` header by the gateway.

use crate::{Error, Gateway};

pub const CHAT_URL: &str = "https://integrate.api.nvidia.com/v1/chat/completions";
/// Strong, multilingual, free-tier model on the NVIDIA API catalog. Configurable.
pub const DEFAULT_MODEL: &str = "meta/llama-3.3-70b-instruct";
/// Name under which the key is stored (`kairo-keys` secret store).
pub const KEY_NAME: &str = "nvidia-api-key";

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub text: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub finish: String,
    /// How many items were redacted before sending.
    pub redactions: usize,
}

/// Request body after redaction, plus the redaction count.
pub fn build_body(
    gw: &Gateway,
    model: &str,
    messages: &[Message],
    max_tokens: u32,
    temperature: f32,
) -> (serde_json::Value, usize) {
    let mut redactions = 0;
    let msgs: Vec<serde_json::Value> = messages
        .iter()
        .map(|m| {
            let (text, n) = gw.redact(&m.content);
            redactions += n;
            serde_json::json!({ "role": m.role, "content": text })
        })
        .collect();
    (
        serde_json::json!({
            "model": model,
            "messages": msgs,
            "max_tokens": max_tokens,
            "temperature": temperature,
            "stream": false,
        }),
        redactions,
    )
}

pub fn parse_reply(v: &serde_json::Value) -> Result<(String, u64, u64, String), Error> {
    let choice = &v["choices"][0];
    let text = choice["message"]["content"]
        .as_str()
        .ok_or_else(|| Error::Response("no message content".into()))?
        .to_string();
    Ok((
        text,
        v["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
        v["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        choice["finish_reason"]
            .as_str()
            .unwrap_or("stop")
            .to_string(),
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn chat(
    gw: &Gateway,
    api_key: &str,
    model: &str,
    messages: &[Message],
    max_tokens: u32,
    temperature: f32,
    purpose: &str,
    chunk_ids: &[String],
) -> Result<Reply, Error> {
    let (body, redactions) = build_body(gw, model, messages, max_tokens, temperature);
    let v = gw
        .post_json(CHAT_URL, api_key, &body, purpose, chunk_ids, redactions)
        .map_err(|e| match e {
            Error::Status { status: 401, .. } | Error::Status { status: 403, .. } => {
                Error::Blocked(
                    "NVIDIA rejected the API key (run: kairo-core key set nvidia)".into(),
                )
            }
            other => other,
        })?;
    let (text, prompt_tokens, completion_tokens, finish) = parse_reply(&v)?;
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
    use crate::DEFAULT_ALLOWLIST;
    use kairo_secrets::Scanner;

    #[test]
    fn body_is_redacted_and_reply_parsed() {
        let gw = Gateway::new(
            DEFAULT_ALLOWLIST,
            Scanner::builtin().unwrap(),
            Box::new(|_| Ok(())),
        );
        let msgs = [Message {
            role: "user".into(),
            content:
                "Call 9876543210 about NVIDIA_API_KEY=nvapi-FAKE0TEST0KEY0DO0NOT0USE0000000000"
                    .into(),
        }];
        let (body, n) = build_body(&gw, DEFAULT_MODEL, &msgs, 100, 0.1);
        let s = body.to_string();
        assert!(
            !s.contains("9876543210") && !s.contains("nvapi-FAKE"),
            "{s}"
        );
        assert_eq!(n, 2);
        assert_eq!(body["model"], DEFAULT_MODEL);
        let reply = serde_json::json!({
            "choices": [{"message": {"content": "Hi [1]"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 12, "completion_tokens": 3}
        });
        assert_eq!(
            parse_reply(&reply).unwrap(),
            ("Hi [1]".into(), 12, 3, "stop".into())
        );
        assert!(parse_reply(&serde_json::json!({})).is_err());
    }
}
