# SP-1 results: llama.cpp GPU backends & installer size

Machine: i7-12650H laptop · NVIDIA RTX 3050 Laptop 4 GB (driver 610.91) · Intel UHD (integrated) · Windows 11
llama.cpp official prebuilt release **b12823** (Vulkan, CUDA 12.4, CPU builds; zip sha256 verified against GitHub digests)
Models: Llama-3.2-3B-Instruct Q4_K_M (2.0 GB), Qwen2.5-7B-Instruct Q4_K_M (4.7 GB); sha256 verified
Tool: `llama-bench` (pp = prompt processing tokens/s, tg = generation tokens/s). Speed only, **answer quality not measured**.

## Size (what Kairo would ship)
| Backend | Runtime libs (raw) | Minimal set compressed (core + backend + 4 CPU variants) |
|---|---|---|
| CPU only | 28 MB | **4.1 MB** |
| **Vulkan** | 73 MB | **17.9 MB** |
| CUDA 12.4 | 1,399 MB | **750.6 MB** (ggml-cuda 798 MB + cuBLASLt 474 MB + cuBLAS 100 MB raw) |

## Speed: default settings
| Model | Backend / device | GPU layers | pp512 | pp1500 | tg128 |
|---|---|---|---|---|---|
| 3B | CUDA · RTX 3050 | all | 2,517 | 2,398 | 49.8 |
| 3B | Vulkan · RTX 3050 | all | 2,488 | **419** ⚠️ | **53.1** |
| 3B | Vulkan · Intel UHD iGPU | all | 172 | 149 | 13.3 |
| 3B | CPU · 6 threads | 0 | 66 | 65 | 16.4 |
| 7B | CUDA · RTX 3050 | 20/28 | 160 | 177 | 16.0 |
| 7B | Vulkan · RTX 3050 | 20/28 | 162 | 154 | **4.9** ⚠️ |
| 7B | CPU · 6 threads | 0 | 33 | 33 | 8.4 |

## Speed: tuned Vulkan (fixes the ⚠️ rows)
| Model | Setting | pp1500 / pp512 | tg |
|---|---|---|---|
| 3B | fa=0, ubatch 512 (default) | 292 | n/a |
| 3B | fa=1, ubatch 512 | 453 | n/a |
| 3B | fa=0, ubatch 256 | 1,926 | n/a |
| 3B | **fa=1, ubatch 256** | **2,263** (94% of CUDA) | n/a |
| 7B | fa=1, 8 GPU layers | 630 (pp512) | 10.8 |
| 7B | **fa=1, 12 GPU layers** | 159 (pp512) | **12.2** (76% of CUDA@20) |
| 7B | fa=1, 16 GPU layers | 144 (pp512) | 7.5 |

Cause: with a 4 GB card, the default compute buffers (ubatch 512) and too many offloaded layers exceed VRAM, and the driver spills into shared system memory.

## Derived time-to-first-token for a typical Kairo prompt (~1,850 tokens: 300 instructions + 1,500 evidence + 50 question)
| Setup | TTFT ≈ | Generation |
|---|---|---|
| 3B · Vulkan tuned · RTX 3050 | **~0.8 s** | ~53 t/s |
| 7B · Vulkan tuned (12 layers) · RTX 3050 | ~12 s | ~12 t/s |
| 3B · Vulkan · Intel iGPU | ~12 s | ~13 t/s |
| 3B · CPU 6 threads | ~28 s | ~16 t/s |

Computed from measured pp rates (prompt caching only saves the fixed ~300-token instruction prefix, since evidence changes per question).
