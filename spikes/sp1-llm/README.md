# SP-1 spike: llama.cpp GPU backends & installer size

Throwaway measurements. **Result and decision: [ADR-0004](../../docs/adr/0004-llm-backend.md).** Tables: [results.md](results.md) (raw `llama-bench` output: `results_raw.md`).

## Reproduce
1. Download llama.cpp release `b12823` Windows zips (`vulkan-x64`, `cpu-x64`, `cuda-12.4-x64` + `cudart-...-12.4-x64`) from https://github.com/ggml-org/llama.cpp/releases/tag/b12823 into `vendor/`, check the sha256 digests shown on the release page, unzip into `vendor/vulkan`, `vendor/cpu`, `vendor/cuda`.
2. Download GGUF models into `models/` (sha256 in `config/models.yaml`): `bartowski/Llama-3.2-3B-Instruct-GGUF` (Q4_K_M), `bartowski/Qwen2.5-7B-Instruct-GGUF` (Q4_K_M).
3. Run, e.g.:
```bash
vendor/vulkan/llama-bench.exe --list-devices
vendor/vulkan/llama-bench.exe -m models/Llama-3.2-3B-Instruct-Q4_K_M.gguf -ngl 99 -dev Vulkan0 -p 512,1500 -n 128 -fa 1 -ub 256
vendor/cuda/llama-bench.exe   -m models/Llama-3.2-3B-Instruct-Q4_K_M.gguf -ngl 99 -p 512,1500 -n 128
```
`vendor/` and `models/` are git-ignored (≈ 8 GB).
