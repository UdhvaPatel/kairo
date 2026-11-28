# ADR-0004: llama.cpp with the Vulkan backend by default; no CUDA in the installer; VRAM-aware auto-configuration

- **Status:** Accepted (spike SP-1)
- **Date:** 2026-11-27
- **Related:** README §13.3, §16, §19; backlog S12; `config/models.yaml`; spike `spikes/sp1-llm/` (full tables in `results.md`)

## Context
Local answer generation must run on NVIDIA, AMD and Intel GPUs (and CPU-only machines) without breaking the < 50 MB installer target. llama.cpp's CUDA build needs several hundred MB of NVIDIA libraries.

## Method
Official prebuilt llama.cpp release **b12823** (Vulkan, CUDA 12.4, CPU; hashes verified) with `llama-bench`, the same engine Kairo will embed via Rust bindings. Models: Llama-3.2-3B-Instruct and Qwen2.5-7B-Instruct, both Q4_K_M. Machine: i7-12650H laptop, **RTX 3050 Laptop 4 GB** (a common low-end discrete GPU), Intel UHD integrated GPU.

> Scope: speed and size only. **Answer quality of 3B vs 7B was not measured.** That's a Phase 1 eval task.

## Evidence

**Size (compressed, minimal runtime):** CPU 4.1 MB · **Vulkan 17.9 MB** · CUDA 12.4 **750.6 MB**

**Speed (tokens/s):**
| Case | CUDA | Vulkan (tuned) | Vulkan / CUDA |
|---|---|---|---|
| 3B all-GPU, generation | 49.8 | **53.1** | **107%** |
| 3B all-GPU, 1,500-token prompt | 2,398 | **2,263** (fa=1, ubatch 256) | **94%** |
| 7B partial offload, generation | 16.0 (20 layers) | **12.2** (12 layers) | **76%** |
| 3B on Intel UHD iGPU (Vulkan only) | n/a | 149 prompt / 13.3 gen | n/a |
| 3B CPU only (6 threads) | n/a | 65 prompt / 16.4 gen | n/a |

**Critical finding:** with default settings, Vulkan collapsed on the 4 GB card (1,500-token prompt: 419 t/s; 7B with 20 layers: 4.9 t/s, slower than CPU-only) because buffers and layers overflowed VRAM into shared system memory. **Flash attention + ubatch 256 + fewer offloaded layers fixed it.** Configuration must be automatic.

**Derived time-to-first-token** for a typical ~1,850-token Kairo prompt: 3B on RTX 3050 **~0.8 s**; 7B (partial) ~12 s; 3B on iGPU ~12 s; 3B CPU ~28 s.

## Decision
1. **Runtime: llama.cpp, Vulkan backend by default**, embedded through Rust bindings (Phase 1). CPU backend always included as fallback. **+18 MB** to the installer.
2. **No CUDA add-on in the MVP.** On the tested hardware Vulkan was 76–107% of CUDA; 750 MB extra isn't justified. Revisit only for large-VRAM users if Pro-tier benchmarks show a big gap.
3. **VRAM-aware auto-configuration (required):**
   - flash attention **on**, ubatch **256** on GPUs with ≤ 6 GB VRAM
   - GPU layers computed from *free* VRAM minus a safety margin (≥ 1 GB for the desktop and other apps); never exceed it
   - re-check free VRAM before each load (games or other apps may be using it)
   - startup self-benchmark (~5 s, once) picks GPU vs CPU and records tokens/s
4. **Tier mapping (updates README §13.3):**
   | Tier | Hardware | Local model | Expected |
   |---|---|---|---|
   | Lite | no discrete GPU (CPU / iGPU) | **local answers off by default**; instant search + cited passages; cloud (Balanced) or an opt-in 1–1.5B model with short evidence | 3B would take 12–28 s to first token |
   | Standard | discrete GPU 4–6 GB | **3B Q4 fully on GPU** | ~0.8 s first token, ~50 t/s |
   | Pro | discrete GPU ≥ 8 GB | 7–8B Q4 fully on GPU | to be measured on an 8 GB card |
5. Models are downloaded after install, hash-verified (GGUF only).

## Consequences
- ✅ One small runtime works on NVIDIA, AMD and Intel GPUs; installer target still reachable (Vulkan +18 MB, CPU +4 MB)
- ✅ Standard tier answers start in under a second on a common 4 GB laptop GPU
- ⚠️ **Lite-tier machines can't give fast local answers with a 3B model.** Product must lead with instant search + cited passages and offer cloud or a small model honestly
- ⚠️ 7B models need ≥ 8 GB VRAM to be pleasant; the README's "Standard = 7–8B" assumption is revised
- ⚠️ Vulkan performance depends on settings and drivers. Auto-config + self-benchmark are P0, and driver issues need a CPU fallback
- 🔁 **Follow-ups:**
  - Phase 1: build Rust bindings with Vulkan in CI (Vulkan SDK on the build machine), confirm speeds match `llama-bench`
  - Measure answer quality (3B vs 7B vs cloud) on the eval set with citations
  - Test an AMD GPU, an 8 GB+ NVIDIA card, and the cheap reference laptop (SP-8)
  - Try a 1–1.5B model and NVIDIA Nemotron Nano 4B for Lite/Standard tiers
  - Measure real prompt-cache savings once the prompt format is fixed
