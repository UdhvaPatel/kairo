//! Sandboxed LLM worker (ADR-0013). Runs inside an AppContainer with no network capability
//! and read access to the model folder only; talks JSON lines over stdin/stdout.
//!
//! Built without the `engine` feature it answers `devices` with `engine: false` and refuses
//! everything else, so the workspace builds without CMake.

use kairo_llm::protocol::{Event, Request};
use std::io::{BufRead, Write};

fn send(ev: &Event) -> bool {
    let mut out = std::io::stdout().lock();
    match serde_json::to_string(ev) {
        Ok(s) => writeln!(out, "{s}").and_then(|()| out.flush()).is_ok(),
        Err(_) => false,
    }
}

fn main() {
    let mut engine = engine::Engine::new();
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let req: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                send(&Event::Error {
                    msg: format!("bad request: {e}"),
                });
                continue;
            }
        };
        if matches!(req, Request::Shutdown) {
            break;
        }
        engine.handle(req, &mut |ev| send(&ev));
    }
}

#[cfg(not(feature = "engine"))]
mod engine {
    use kairo_llm::protocol::{Event, Request};

    pub struct Engine;

    impl Engine {
        pub fn new() -> Self {
            Engine
        }

        pub fn handle(&mut self, req: Request, emit: &mut dyn FnMut(Event) -> bool) {
            let ev = match req {
                Request::Devices => Event::Devices {
                    devices: Vec::new(),
                    engine: false,
                },
                _ => Event::Error {
                    msg: "worker built without the llama.cpp engine (cargo build -p kairo-llm --features engine)".into(),
                },
            };
            emit(ev);
        }
    }
}

#[cfg(feature = "engine")]
mod engine {
    use kairo_llm::protocol::{Device, Event, LoadParams, Request};
    use llama_cpp_2::context::LlamaContext;
    use llama_cpp_2::context::params::LlamaContextParams;
    use llama_cpp_2::llama_backend::LlamaBackend;
    use llama_cpp_2::llama_batch::LlamaBatch;
    use llama_cpp_2::model::params::LlamaModelParams;
    use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
    use llama_cpp_2::sampling::LlamaSampler;
    use llama_cpp_2::token::LlamaToken;
    use llama_cpp_2::{LlamaBackendDeviceType, list_llama_ggml_backend_devices};
    use std::num::NonZeroU32;
    use std::time::Instant;

    /// The loaded model and its context. The context borrows the model, so both live in one
    /// leaked allocation for the life of the worker process (one model per worker).
    struct Loaded {
        model: &'static LlamaModel,
        ctx: LlamaContext<'static>,
        /// Tokens currently in the KV cache (for prompt caching).
        cached: Vec<LlamaToken>,
        n_batch: usize,
    }

    pub struct Engine {
        backend: Option<LlamaBackend>,
        loaded: Option<Loaded>,
    }

    impl Engine {
        pub fn new() -> Self {
            let backend = LlamaBackend::init().ok().map(|mut b| {
                b.void_logs(); // stdout is the protocol channel
                b
            });
            Engine {
                backend,
                loaded: None,
            }
        }

        pub fn handle(&mut self, req: Request, emit: &mut dyn FnMut(Event) -> bool) {
            let result = match req {
                Request::Devices => {
                    emit(devices());
                    Ok(())
                }
                Request::Load(p) => self.load(&p, emit),
                Request::Generate {
                    messages,
                    max_tokens,
                    temperature,
                    seed,
                } => self.generate(&messages, max_tokens, temperature, seed, emit),
                Request::Shutdown => Ok(()),
            };
            if let Err(msg) = result {
                emit(Event::Error { msg });
            }
        }

        fn load(
            &mut self,
            p: &LoadParams,
            emit: &mut dyn FnMut(Event) -> bool,
        ) -> Result<(), String> {
            if self.loaded.is_some() {
                return Err("a model is already loaded; start a new worker".into());
            }
            let backend = self
                .backend
                .as_ref()
                .ok_or("llama backend failed to start")?;
            let t = Instant::now();
            let mparams = LlamaModelParams::default().with_n_gpu_layers(p.n_gpu_layers);
            let model = LlamaModel::load_from_file(backend, &p.model, &mparams)
                .map_err(|e| format!("load model: {e}"))?;
            let model: &'static LlamaModel = Box::leak(Box::new(model));
            let n_ctx_train = model.n_ctx_train();
            let n_ctx = p.n_ctx.min(n_ctx_train.max(512));
            let flash = if p.flash_attn {
                llama_cpp_sys_2::LLAMA_FLASH_ATTN_TYPE_ENABLED
            } else {
                llama_cpp_sys_2::LLAMA_FLASH_ATTN_TYPE_DISABLED
            };
            let cparams = LlamaContextParams::default()
                .with_n_ctx(NonZeroU32::new(n_ctx))
                .with_n_batch(p.n_batch)
                .with_n_ubatch(p.n_ubatch)
                .with_n_threads(p.threads as i32)
                .with_n_threads_batch(p.threads as i32)
                .with_flash_attention_policy(flash);
            let ctx = model
                .new_context(backend, cparams)
                .map_err(|e| format!("create context: {e}"))?;
            self.loaded = Some(Loaded {
                model,
                ctx,
                cached: Vec::new(),
                n_batch: p.n_batch.max(1) as usize,
            });
            emit(Event::Loaded {
                ms: t.elapsed().as_millis() as u64,
                n_ctx,
                n_ctx_train,
            });
            Ok(())
        }

        fn generate(
            &mut self,
            messages: &[kairo_llm::protocol::ChatMessage],
            max_tokens: u32,
            temperature: f32,
            seed: u32,
            emit: &mut dyn FnMut(Event) -> bool,
        ) -> Result<(), String> {
            let l = self.loaded.as_mut().ok_or("no model loaded")?;
            let tmpl = l
                .model
                .chat_template(None)
                .map_err(|e| format!("chat template: {e}"))?;
            let chat: Vec<LlamaChatMessage> = messages
                .iter()
                .map(|m| LlamaChatMessage::new(m.role.clone(), m.content.clone()))
                .collect::<Result<_, _>>()
                .map_err(|e| format!("message: {e}"))?;
            let prompt = l
                .model
                .apply_chat_template(&tmpl, &chat, true)
                .map_err(|e| format!("apply template: {e}"))?;
            let vocab = l.model.vocab();
            // The template already contains special tokens (BOS etc.), so parse them.
            let tokens = vocab.tokenize(prompt.as_bytes(), false, true);
            let n_ctx = l.ctx.n_ctx() as usize;
            if tokens.len() + max_tokens as usize > n_ctx {
                return Err(format!(
                    "prompt too long: {} tokens + {max_tokens} to generate > context {n_ctx}",
                    tokens.len()
                ));
            }

            // Prompt caching: keep the KV cache for the longest common prefix.
            let mut keep = l
                .cached
                .iter()
                .zip(&tokens)
                .take_while(|(a, b)| a == b)
                .count();
            if keep == tokens.len() {
                keep -= 1; // re-decode the last token to get fresh logits
            }
            l.ctx
                .clear_kv_cache_seq(Some(0), Some(keep as u32), None)
                .map_err(|e| format!("kv cache: {e}"))?;
            l.cached.truncate(keep);

            let t0 = Instant::now();
            let mut batch = LlamaBatch::new(l.n_batch, 1);
            let rest = &tokens[keep..];
            for (ci, chunk) in rest.chunks(l.n_batch).enumerate() {
                batch.clear();
                let last_chunk = (ci + 1) * l.n_batch >= rest.len();
                for (i, &tok) in chunk.iter().enumerate() {
                    let pos = (keep + ci * l.n_batch + i) as i32;
                    let is_last = last_chunk && i + 1 == chunk.len();
                    batch
                        .add(tok, pos, &[0], is_last)
                        .map_err(|e| e.to_string())?;
                }
                l.ctx
                    .decode(&mut batch)
                    .map_err(|e| format!("decode prompt: {e}"))?;
            }
            l.cached.extend_from_slice(rest);
            let prompt_ms = t0.elapsed().as_millis() as u64;

            let mut sampler = if temperature <= 0.0 {
                LlamaSampler::greedy()
            } else {
                LlamaSampler::chain_simple([
                    LlamaSampler::top_k(40),
                    LlamaSampler::top_p(0.9, 1),
                    LlamaSampler::temp(temperature),
                    LlamaSampler::dist(seed),
                ])
            };
            let t1 = Instant::now();
            let mut n_gen = 0u32;
            let mut finish = "length";
            let mut pending: Vec<u8> = Vec::new(); // bytes of a split UTF-8 character
            let mut pos = tokens.len() as i32;
            let mut logits_idx = batch.n_tokens() - 1;
            while n_gen < max_tokens {
                let tok = sampler.sample(&l.ctx, logits_idx);
                sampler.accept(tok);
                if vocab.is_eog(tok) {
                    finish = "stop";
                    break;
                }
                n_gen += 1;
                pending.extend(vocab.token_to_piece(tok, false, None));
                let valid = match std::str::from_utf8(&pending) {
                    Ok(_) => pending.len(),
                    Err(e) => e.valid_up_to(),
                };
                if valid > 0 {
                    let text = String::from_utf8_lossy(&pending[..valid]).into_owned();
                    pending.drain(..valid);
                    if !emit(Event::Token { text }) {
                        return Err("client went away".into());
                    }
                }
                batch.clear();
                batch.add(tok, pos, &[0], true).map_err(|e| e.to_string())?;
                pos += 1;
                logits_idx = 0;
                l.ctx
                    .decode(&mut batch)
                    .map_err(|e| format!("decode: {e}"))?;
                l.cached.push(tok);
            }
            if !pending.is_empty() {
                emit(Event::Token {
                    text: String::from_utf8_lossy(&pending).into_owned(),
                });
            }
            emit(Event::Done {
                prompt_tokens: tokens.len() as u32,
                cached_tokens: keep as u32,
                gen_tokens: n_gen,
                prompt_ms,
                gen_ms: t1.elapsed().as_millis() as u64,
                finish: finish.into(),
            });
            Ok(())
        }
    }

    fn devices() -> Event {
        let devices = list_llama_ggml_backend_devices()
            .into_iter()
            .map(|d| Device {
                name: if d.description.is_empty() {
                    d.name
                } else {
                    d.description
                },
                kind: match d.device_type {
                    LlamaBackendDeviceType::Gpu => "gpu",
                    LlamaBackendDeviceType::IntegratedGpu => "igpu",
                    LlamaBackendDeviceType::Cpu => "cpu",
                    _ => "other",
                }
                .into(),
                memory_total: d.memory_total as u64,
                memory_free: d.memory_free as u64,
            })
            .collect();
        Event::Devices {
            devices,
            engine: true,
        }
    }
}
