//! Local LLM (README §13, ADR-0004, ADR-0013).
//!
//! llama.cpp runs in `kairo-llm-worker`, a separate process inside an **AppContainer with no
//! network capability** and read access only to the model folder, under a Job Object memory
//! limit. A malicious model file or prompt can crash or confuse the worker but can't reach the
//! network or the user's files. Kairo talks to it over stdio ([`protocol`]).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod protocol;

use protocol::{ChatMessage, Device, Event, LoadParams, Request};

const GIB: u64 = 1 << 30;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("worker: {0}")]
    Worker(String),
    #[error("worker did not answer within {0} s")]
    Timeout(u64),
    #[error("worker exited")]
    Exited,
    #[error("stopped")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the model manifest tells us before loading (avoids parsing GGUF in the broker).
#[derive(Debug, Clone, Copy)]
pub struct ModelInfo {
    pub file_bytes: u64,
    pub layers: u32,
}

/// VRAM-aware settings (ADR-0004):
/// - flash attention on; ubatch 256 on GPUs with ≤ 6 GB (default ubatch overflowed a 4 GB
///   card into shared memory and made Vulkan 5× slower);
/// - GPU layers from **free** VRAM minus a 1 GB safety margin and room for the KV cache;
///   never more than fits; CPU-only when there is no GPU.
pub fn auto_config(
    model_path: &str,
    info: ModelInfo,
    devices: &[Device],
    n_ctx: u32,
    threads: u32,
) -> LoadParams {
    let gpu = devices
        .iter()
        .filter(|d| d.kind == "gpu" || d.kind == "igpu")
        .max_by_key(|d| (d.kind == "gpu", d.memory_free));
    // KV cache + compute buffers for a 3–8B model at this context, rough upper bound.
    let overhead = GIB / 2 + u64::from(n_ctx) * 64 * 1024;
    let (n_gpu_layers, small_vram) = match gpu {
        Some(d) if d.kind == "gpu" => {
            let usable = d.memory_free.saturating_sub(GIB + overhead);
            let per_layer = info.file_bytes / u64::from(info.layers.max(1) + 1);
            let layers = if usable >= info.file_bytes {
                info.layers + 1 // all layers + output layer
            } else {
                (usable / per_layer.max(1)) as u32
            };
            (layers, d.memory_total <= 6 * GIB)
        }
        // Integrated GPUs share system RAM; SP-1 measured 3B on Intel UHD ≈ CPU speed for
        // generation, so keep it simple: CPU.
        _ => (0, true),
    };
    LoadParams {
        model: model_path.to_string(),
        n_gpu_layers,
        n_ctx,
        n_batch: 512,
        n_ubatch: if small_vram { 256 } else { 512 },
        flash_attn: true,
        threads: threads.max(1),
    }
}

/// Memory limit for the worker's Job Object: the model plus room for context and buffers.
pub fn worker_memory_limit(info: ModelInfo) -> usize {
    (info.file_bytes + 3 * GIB) as usize
}

#[derive(Debug, Clone, Default)]
pub struct Generation {
    pub text: String,
    pub prompt_tokens: u32,
    pub cached_tokens: u32,
    pub gen_tokens: u32,
    pub prompt_ms: u64,
    pub gen_ms: u64,
    pub finish: String,
}

/// Client for one worker process.
pub struct LocalLlm {
    #[cfg(windows)]
    child: kairo_sandbox::Child,
    writer: std::fs::File,
    events: std::sync::mpsc::Receiver<std::result::Result<Event, String>>,
}

#[cfg(windows)]
impl LocalLlm {
    /// Start the worker in its AppContainer with read access to `model_dir` only.
    pub fn start(
        worker: &std::path::Path,
        model_dir: &std::path::Path,
        memory_bytes: usize,
    ) -> Result<Self> {
        use std::io::BufRead;
        let ac = kairo_sandbox::AppContainer::open("Kairo.LlmWorker")?;
        if let Some(dir) = worker.parent() {
            // The worker exe and the DLLs next to it.
            ac.grant_read_dir(dir)?;
        }
        ac.grant_read_dir(model_dir)?;
        let mut child = kairo_sandbox::spawn(worker, &ac, memory_bytes)?;
        let writer = child.stdin.take().ok_or(Error::Exited)?;
        let stdout = child.stdout.take().ok_or(Error::Exited)?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let ev =
                    serde_json::from_str::<Event>(&line).map_err(|e| format!("bad event: {e}"));
                if tx.send(ev).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            writer,
            events: rx,
        })
    }

    pub fn peak_memory(&self) -> usize {
        self.child.peak_memory()
    }
}

impl LocalLlm {
    fn send(&mut self, req: &Request) -> Result<()> {
        use std::io::Write;
        let s = serde_json::to_string(req).map_err(|e| Error::Worker(e.to_string()))?;
        writeln!(self.writer, "{s}")?;
        self.writer.flush()?;
        Ok(())
    }

    /// Like [`LocalLlm::next`], but checks `stop` every 200 ms while waiting, so a long
    /// prompt evaluation can be abandoned before the first token.
    fn next_until(&self, secs: u64, stop: &dyn Fn() -> bool) -> Result<Event> {
        use std::sync::mpsc::RecvTimeoutError;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        loop {
            if stop() {
                return Err(Error::Cancelled);
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout(secs));
            }
            match self
                .events
                .recv_timeout(left.min(std::time::Duration::from_millis(200)))
            {
                Ok(Ok(Event::Error { msg })) => return Err(Error::Worker(msg)),
                Ok(Ok(ev)) => return Ok(ev),
                Ok(Err(e)) => return Err(Error::Worker(e)),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Exited),
            }
        }
    }

    fn next(&self, secs: u64) -> Result<Event> {
        use std::sync::mpsc::RecvTimeoutError;
        match self
            .events
            .recv_timeout(std::time::Duration::from_secs(secs))
        {
            Ok(Ok(Event::Error { msg })) => Err(Error::Worker(msg)),
            Ok(Ok(ev)) => Ok(ev),
            Ok(Err(e)) => Err(Error::Worker(e)),
            Err(RecvTimeoutError::Timeout) => Err(Error::Timeout(secs)),
            Err(RecvTimeoutError::Disconnected) => Err(Error::Exited),
        }
    }

    /// (engine built in?, devices with free memory)
    pub fn devices(&mut self) -> Result<(bool, Vec<Device>)> {
        self.send(&Request::Devices)?;
        match self.next(30)? {
            Event::Devices { devices, engine } => Ok((engine, devices)),
            other => Err(Error::Worker(format!("unexpected {other:?}"))),
        }
    }

    /// Load the model; returns (load ms, context size).
    pub fn load(&mut self, p: &LoadParams) -> Result<(u64, u32)> {
        self.send(&Request::Load(p.clone()))?;
        match self.next(300)? {
            Event::Loaded { ms, n_ctx, .. } => Ok((ms, n_ctx)),
            other => Err(Error::Worker(format!("unexpected {other:?}"))),
        }
    }

    /// Generate a reply, streaming text pieces to `on_token`.
    pub fn generate(
        &mut self,
        messages: &[ChatMessage],
        max_tokens: u32,
        temperature: f32,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<Generation> {
        self.generate_until(messages, max_tokens, temperature, on_token, &|| false)
    }

    /// [`LocalLlm::generate`], stopping with [`Error::Cancelled`] as soon as `stop` returns
    /// true after a token. The worker is then mid-reply, so drop this `LocalLlm` (which shuts
    /// the worker down) rather than reusing it.
    pub fn generate_until(
        &mut self,
        messages: &[ChatMessage],
        max_tokens: u32,
        temperature: f32,
        on_token: &mut dyn FnMut(&str),
        stop: &dyn Fn() -> bool,
    ) -> Result<Generation> {
        if stop() {
            return Err(Error::Cancelled);
        }
        self.send(&Request::Generate {
            messages: messages.to_vec(),
            max_tokens,
            temperature,
            seed: 42,
        })?;
        let mut out = Generation::default();
        loop {
            // A long prompt on CPU can take minutes before the first token (ADR-0011).
            match self.next_until(600, stop)? {
                Event::Token { text } => {
                    on_token(&text);
                    out.text.push_str(&text);
                    if stop() {
                        return Err(Error::Cancelled);
                    }
                }
                Event::Done {
                    prompt_tokens,
                    cached_tokens,
                    gen_tokens,
                    prompt_ms,
                    gen_ms,
                    finish,
                } => {
                    out.prompt_tokens = prompt_tokens;
                    out.cached_tokens = cached_tokens;
                    out.gen_tokens = gen_tokens;
                    out.prompt_ms = prompt_ms;
                    out.gen_ms = gen_ms;
                    out.finish = finish;
                    return Ok(out);
                }
                other => return Err(Error::Worker(format!("unexpected {other:?}"))),
            }
        }
    }
}

impl Drop for LocalLlm {
    fn drop(&mut self) {
        let _ = self.send(&Request::Shutdown);
        #[cfg(windows)]
        if self.child.wait(2000).is_none() {
            self.child.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(kind: &str, total_gb: f64, free_gb: f64) -> Device {
        Device {
            name: "x".into(),
            kind: kind.into(),
            memory_total: (total_gb * GIB as f64) as u64,
            memory_free: (free_gb * GIB as f64) as u64,
        }
    }

    const LLAMA3B: ModelInfo = ModelInfo {
        file_bytes: 2_019_377_696,
        layers: 28,
    };

    #[test]
    fn vram_aware_config_follows_adr_0004() {
        // RTX 3050 Laptop 4 GB, idle (~3.9 GB free): 3B fits fully, ubatch 256, flash attn.
        let p = auto_config(
            "m.gguf",
            LLAMA3B,
            &[dev("cpu", 32.0, 20.0), dev("gpu", 4.0, 3.9)],
            4096,
            6,
        );
        assert_eq!(p.n_gpu_layers, 29);
        assert_eq!(p.n_ubatch, 256);
        assert!(p.flash_attn);
        // Same card busy (a game uses VRAM): partial offload, never more than fits.
        let p = auto_config("m.gguf", LLAMA3B, &[dev("gpu", 4.0, 2.2)], 4096, 6);
        assert!(
            p.n_gpu_layers > 0 && p.n_gpu_layers < 29,
            "{}",
            p.n_gpu_layers
        );
        // Nearly full: CPU.
        assert_eq!(
            auto_config("m.gguf", LLAMA3B, &[dev("gpu", 4.0, 1.0)], 4096, 6).n_gpu_layers,
            0
        );
        // Big card: everything on GPU, default ubatch.
        let p = auto_config("m.gguf", LLAMA3B, &[dev("gpu", 12.0, 11.0)], 4096, 6);
        assert_eq!((p.n_gpu_layers, p.n_ubatch), (29, 512));
        // No GPU / integrated only: CPU.
        assert_eq!(
            auto_config("m.gguf", LLAMA3B, &[dev("igpu", 16.0, 8.0)], 4096, 6).n_gpu_layers,
            0
        );
        assert_eq!(auto_config("m.gguf", LLAMA3B, &[], 4096, 0).threads, 1);
    }
}
