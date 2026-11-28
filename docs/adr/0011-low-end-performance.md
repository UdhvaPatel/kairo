# ADR-0011: Performance on low-end hardware (SP-8)

- **Status:** Accepted with a pending check (warm run done; cold-start run after reboot pending; CI runner numbers pending first push)
- **Date:** 2026-11-28
- **Related:** README §13.3, §19; ADR-0004, -0005, -0007, -0009; kit `spikes/sp8-kit/`

## Context
SP-8 asked whether the README §19 targets hold on a budget laptop. No spare laptop was available, and a VirtualBox VM ran in "snail mode" (Windows Memory Integrity forces VirtualBox onto the Hyper-V compatibility layer), which makes VM timings meaningless. Turning off Memory Integrity was rejected: it would weaken the developer machine's security for a benchmark.

## Method
1. **Constrained run on the dev PC** (`sp8-runner`): every benchmark runs inside a Job Object pinned to **2 Intel E-cores** (efficiency class 0 on the i7-12650H; similar in speed to budget laptop cores), memory capped at 8 GB, all child processes included. Disk stays NVMe (best case).
2. **GitHub Windows runner** (`perf` CI job): the same benchmarks on modest cloud hardware for every push.
3. Beta telemetry (opt-in, timings only) later confirms on real customer machines.

## Evidence: 2 E-cores, warm start (2026-11-28)
| Check | Result | Target / note |
|---|---|---|
| File discovery, 228,653 files | **1.96 s** (after fix below; 3.5 s before) | < 1 min ✅ |
| Encrypted keyword search, 100k chunks (64K blocks + cache) | p50 **0.080 ms** vs plain 0.069 ms (+16%) | < 20% overhead ✅ |
| Vector search, 100k (brute force) | 5.6 ms (10.3 ms single thread) | fits answer lane ✅ |
| DPAPI unwrap | 0.4 ms | ✅ |
| Sandboxed parsing (AppContainer) | median **1.3 ms**/small file; worker spawn 90 ms | ✅ |
| **Embeddings e5-small int8** | **9.7 chunks/s**; query 7.3 ms | ⚠️ below 30/s CPU target; queries fine |
| **Local 3B model, CPU only** | prompt **15 tokens/s**, generation **7.4 tokens/s** | ⚠️ a 1,850-token prompt ≈ **2 minutes** to first token |
| Peak memory | scan 74 MB · index bench 790 MB · embeddings 1.5 GB (incl. Python) · 3B model 1.8 GB | fits 8 GB |

### Finding: thread pools must respect the CPU affinity mask
Under the 2-core limit, `kairo-core scan` still started 8 threads (`available_parallelism` reported the machine's 16 logical CPUs). Fixed in `kairo-ingest`: `usable_cpus()` now reads the process affinity mask (`GetProcessAffinityMask`). Result: 2 threads, **3.5 s → 1.96 s**. Every Kairo thread pool (walker, parsers, embeddings, search) must size itself from `usable_cpus()`.

## Decision
1. **Lite tier (no discrete GPU, weak CPU):**
   - Keyword search + file-name search are the core experience: they're fast even on 2 slow cores.
   - **Embeddings run as a slow background trickle** (~10 chunks/s: about 3 hours per 100k chunks), prioritized by recency and use, paused on battery. Search quality improves over hours/days, and the UI says so ("Smart search: 34% ready").
   - **Local answer generation is off by default** (2 minutes to first token). Answers via cloud (Balanced) or show cited passages only. This confirms ADR-0004's Lite-tier decision with harder numbers.
2. **Revised performance table entries (README §19):** embedding throughput target is per tier: Lite ≥ 8 chunks/s (2 E-cores), Standard CPU ≥ 30/s, GPU ≥ 80/s.
3. **All thread pools use `usable_cpus()`** (backlog S19).
4. **Static embeddings as a fast first pass** (backlog S15) move from "idea" to **P1** because of the Lite-tier number.

## Consequences
- ✅ Discovery, encryption, parsing and keyword/vector search hold their targets on 2 slow cores
- ⚠️ Smart (embedding) search on budget laptops takes hours to be complete for large folders; the product must communicate progress honestly
- ⚠️ This is a *simulation*: E-cores on a modern laptop with NVMe. Real budget machines (older CPUs, eMMC/HDD, thermal throttling) may be slower. Beta telemetry and, if possible, a borrowed laptop should confirm
- 🔁 **Pending:**
  - Cold-start run after reboot (manual step 11b)
  - First CI `perf` run numbers (after the repo is pushed)
  - 4-core variant (`-Cores 4`) for a mid-range estimate
