# SP-8 kit: "cheap laptop" performance check

Decision and numbers: [ADR-0011](../../docs/adr/0011-low-end-performance.md).

- `runner/`: `sp8-runner`, runs a command inside a Windows Job Object limited to N slow cores (lowest efficiency class first = Intel E-cores), an optional CPU-rate cap and a memory cap. Child processes inherit the limits.
- `run-sp8.ps1`: runs all checks (file discovery, encrypted index/vectors/key, embeddings, sandboxed parsing, CPU-only 3B model) under those limits and writes `results-<date>-<cold|warm>-c<cores>-r<rate>.md` (counts and timings; the parsing table lists synthetic test-file names only).
- The same benchmarks also run in CI (`perf` job in `.github/workflows/ci.yml`) on GitHub's Windows runners.

```powershell
cd D:\Projects\Kairo\spikes\sp8-kit\runner; cargo build --release
powershell -ExecutionPolicy Bypass -File D:\Projects\Kairo\spikes\sp8-kit\run-sp8.ps1            # 2 E-cores
powershell -ExecutionPolicy Bypass -File D:\Projects\Kairo\spikes\sp8-kit\run-sp8.ps1 -Cores 4   # 4 E-cores
```
For a cold start, restart Windows and run it first (the script records minutes since boot).
