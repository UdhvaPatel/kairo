//! JSON-lines protocol between Kairo and the sandboxed LLM worker (stdin → requests,
//! stdout → events). One request at a time; `Generate` streams `Token` events and ends with
//! `Done` or `Error`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    /// "system", "user" or "assistant".
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LoadParams {
    pub model: String,
    /// Layers to offload to the GPU (0 = CPU only, large = all).
    pub n_gpu_layers: u32,
    pub n_ctx: u32,
    pub n_batch: u32,
    /// ADR-0004: 256 on GPUs with ≤ 6 GB VRAM (default ubatch overflowed VRAM).
    pub n_ubatch: u32,
    /// ADR-0004: on, or Vulkan collapsed on a 4 GB card.
    pub flash_attn: bool,
    pub threads: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// GPU/CPU devices with memory, for VRAM-aware configuration.
    Devices,
    Load(LoadParams),
    Generate {
        messages: Vec<ChatMessage>,
        max_tokens: u32,
        temperature: f32,
        seed: u32,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub name: String,
    /// "gpu", "igpu" or "cpu".
    pub kind: String,
    pub memory_total: u64,
    pub memory_free: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum Event {
    Devices {
        devices: Vec<Device>,
        /// False when the worker was built without the llama.cpp engine.
        engine: bool,
    },
    Loaded {
        ms: u64,
        n_ctx: u32,
        n_ctx_train: u32,
    },
    Token {
        text: String,
    },
    Done {
        prompt_tokens: u32,
        /// Prompt tokens reused from the previous request's KV cache (prompt caching).
        cached_tokens: u32,
        gen_tokens: u32,
        prompt_ms: u64,
        gen_ms: u64,
        /// "stop" (end of turn) or "length" (hit max_tokens).
        finish: String,
    },
    Error {
        msg: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_stable() {
        let r = Request::Generate {
            messages: vec![ChatMessage::new("user", "hi")],
            max_tokens: 8,
            temperature: 0.0,
            seed: 1,
        };
        let s = serde_json::to_string(&r).unwrap();
        assert!(s.starts_with(r#"{"op":"generate""#), "{s}");
        assert_eq!(serde_json::from_str::<Request>(&s).unwrap(), r);
        let e: Event = serde_json::from_str(r#"{"ev":"token","text":"x"}"#).unwrap();
        assert_eq!(e, Event::Token { text: "x".into() });
    }
}
