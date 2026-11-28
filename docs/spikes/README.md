# Phase 0 Spikes (Week 2)

A **spike** is a small, time-boxed prototype that answers one risky question before we build on it. Rules:

- **Time box:** 1–3 days each. If it runs over, stop and write down what was learned.
- **Throwaway code** lives in `spikes/<id>/` (not in `crates/`) and is deleted or rewritten properly later.
- **Every spike ends with an ADR** in `docs/adr/` containing hardware, dataset, numbers and the decision.
- **Reference machines:**
  - **Lite:** 8 GB RAM, 4-core laptop CPU, integrated GPU, Windows 11
  - **Pro:** 16–32 GB RAM, NVIDIA RTX (8 GB VRAM), Windows 11

| ID | Spike | Days | ADR | Status |
|---|---|---|---|---|
| SP-1 | GPU backend & installer size | 2 | [ADR-0004](../adr/0004-llm-backend.md) | ✅ Vulkan default (+18 MB vs CUDA 751 MB); needs VRAM-aware settings |
| SP-2 | Multilingual embedding model | 2 | [ADR-0005](../adr/0005-embedding-model.md) | ✅ e5-small chosen; speed target revised (33/s CPU, 95/s GPU) |
| SP-3 | Windows parser sandbox | 3 | [ADR-0006](../adr/0006-parser-sandbox.md) | ✅ passed (AppContainer required) |
| SP-4 | Windows Search bootstrap | 1 | [ADR-0007](../adr/0007-file-discovery-bootstrap.md) | ✅ done: index rejected, parallel walk 8× faster |
| SP-5 | Core process model & IPC | 2 | [ADR-0008](../adr/0008-core-process-model-ipc.md) | ✅ passed |
| SP-6 | Index encryption | 2 | [ADR-0009](../adr/0009-encryption-at-rest.md) | ✅ +6% search overhead; LanceDB dropped; SQLCipher build pending |
| SP-7 | Cloud placeholder detection | 1 | [ADR-0010](../adr/0010-cloud-placeholder-detection.md) | ✅ passed (OneDrive); opening a file downloads it |
| SP-8 | Performance on a cheap laptop | 2 | [ADR-0011](../adr/0011-low-end-performance.md) | 🟨 warm run on 2 E-cores done; cold run + CI numbers pending |
| SP-9 | Multilingual reranker (Phase 1, week 6) | 1 | [ADR-0012](../adr/0012-hybrid-retrieval-reranking.md) | ✅ gte-multilingual-reranker-base, opt-in `--rerank`; multilingual MRR 0.547 → 0.992 |
| SP-10 | Local entailment model for citation checks (week 8) | 1 | [ADR-0014](../adr/0014-answer-verification-safe-rendering.md) | ❌ not adopted: small NLI models keep only 39–45% of true claims; deterministic tier 1 used instead |

Suggested order: **SP-5 → SP-3 → SP-7 → SP-4** (architecture & safety), then **SP-2 → SP-1** (models), then **SP-6 → SP-8**.

---

## SP-1: GPU backend & installer size
**Question:** Can local AI run on NVIDIA, AMD and Intel GPUs without a huge installer?
**Why:** llama.cpp's CUDA build needs several hundred MB of NVIDIA libraries (backlog S12).
**Method:**
1. Build llama.cpp (via Rust bindings) with the **Vulkan** backend, and separately with **CUDA**.
2. Model: one 7–8B instruct model at Q4_K_M; one 1–3B model at Q4_K_M.
3. Measure on the Pro machine: tokens/s (prompt processing and generation), time to first token, VRAM use. Repeat Vulkan on the Lite machine (integrated GPU) and CPU-only.
4. Measure the size of each build's binaries and runtime DLLs.
5. Test prompt-prefix caching: first-token time with a cached 1,500-token system prompt.
**Pass:** Vulkan ≥ 70% of CUDA generation speed on RTX; installer (excluding models) < 50 MB with Vulkan; CUDA package works as an optional download.
**Decide:** default backend; whether CUDA is an optional add-on; model size per hardware tier.

## SP-2: Multilingual embedding model
**Question:** Which small model is fast enough on a laptop CPU and good in English + Hindi/Gujarati?
**Why:** bge-m3 (~570M params) is too slow for the Lite tier (backlog S13).
**Method:**
1. Candidates from `config/models.yaml` (e5-small class, MiniLM multilingual, bge-m3 as quality ceiling), exported to ONNX, fp32 and int8.
2. Dataset: `eval/datasets/synthetic_v1` + a 50-question Hindi/Gujarati/code-mixed set.
3. Measure: chunks/s on Lite CPU (batch 32), memory, Recall@10 via the eval harness, int8 vs fp32 quality loss.
4. Repeat the top 2 with a small multilingual reranker on top.
**Pass:** ≥ 200 chunks/s on Lite CPU (int8); Recall@10 within 5 pts of the best model tested.
**Decide:** default embedding model + reranker; whether Pro tier uses a larger model.

## SP-3: Windows parser sandbox
**Question:** Can pdfium (and DOCX/XLSX parsers) run in a locked-down process?
**Method:**
1. Worker binary started by the parent with: low integrity level (restricted token), **Job Object** (memory cap 512 MB, CPU time cap, kill-on-close, no child processes), no network (Windows Filtering Platform rule or AppContainer without network capabilities).
2. Parent passes **one file handle** and receives text + structure over an anonymous pipe.
3. Try AppContainer too, and note whether pdfium works there.
4. Test corpus: 50 normal PDFs/DOCX/XLSX + malformed files (truncated, deep nesting, zip bomb DOCX, huge images, XML external entity attempt).
5. Verify inside the worker: opening another file fails, network connections fail, memory bomb gets killed.
**Pass:** normal files parse correctly; every malicious case is contained (killed or rejected) without affecting the parent; overhead < 30 ms per file.
**Decide:** low-integrity + Job Object vs AppContainer for v1; worker recycle policy.

## SP-4: Windows Search bootstrap
**Question:** Can Rust read file names/paths/dates from the Windows Search index quickly?
**Method:**
1. Query the Windows Search index (OLE DB `Search.CollatorDSO` provider via the `windows` crate) for files under selected folders.
2. Measure time for 100k entries; handle service disabled / folders not indexed.
3. Build the fallback: parallel directory walk (`jwalk`-style) collecting metadata only.
**Pass:** 100k file names in < 10 s via Windows Search; fallback scan of 100k files in < 60 s on SSD.
**Decide:** use Windows Search when available, fallback otherwise; or fallback only if the API is too fragile.

## SP-5: Core process model & IPC
**Question:** Should the core run as a separate background daemon or inside the Tauri app?
**Method:**
1. Prototype A: core embedded in the Tauri process (Tauri commands).
2. Prototype B: `kairo-core` daemon started at login; app connects through a named pipe with an ACL for the current user only (+ session token).
3. Measure: IPC round-trip latency, memory of each layout, behavior when the window is closed, behavior after a core crash (watchdog restart).
4. Security: try connecting to the pipe from another user account and from a browser page (should be impossible).
**Pass:** indexing continues when the window closes; other users are rejected; round trip < 5 ms.
**Decide:** process layout; finalize `kairo-ipc` protocol (length-prefixed JSON or MessagePack, versioned).

## SP-6: Index encryption
**Question:** How do we encrypt Tantivy and LanceDB at rest without killing speed?
**Method:**
1. Option A: custom Tantivy `Directory` that encrypts segments (AES-256-GCM or XChaCha20-Poly1305), key from the OS keychain.
2. Option B: per-workspace encrypted container (encrypted virtual disk or app-level encrypted file store).
3. For LanceDB: check for an encrypted object-store layer; otherwise Option B.
4. Measure search p95 and indexing throughput vs unencrypted on 100k chunks.
**Pass:** search latency overhead < 20%; key never written to disk in plaintext.
**Decide:** v1 encryption approach; what the MVP does (BitLocker check + warning).

## SP-7: Cloud placeholder detection
**Question:** Can we detect OneDrive/Dropbox/Google Drive "files on demand" without triggering downloads?
**Method:**
1. Set up a OneDrive folder with 1,000 online-only files, and the same for Dropbox and Google Drive if available.
2. Enumerate using only metadata calls; check the attributes in `config/exclusions.yaml` (`RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN`, `OFFLINE`).
3. Watch the OneDrive client and network monitor for any downloads during the scan.
4. Test the opt-in path: user enables "include online-only files" → throttled downloads.
**Pass:** zero downloads triggered by a default scan; correct detection for each provider tested.
**Decide:** detection rules per provider; default behavior and UI wording.

## SP-8: Performance on a cheap laptop
**Question:** Are the README §19 targets realistic?
**Method:**
1. On the Lite machine, index 10k real-world-like files (mix of PDFs, DOCX, XLSX, email exports) with prototype pieces from SP-2/3/4.
2. Measure: indexing time and CPU use while the user works, instant-search p95 (Tantivy prefix + BM25) over ~100k chunks, core memory, disk size of indexes.
3. Use the results to adjust §19 targets if needed.
**Pass:** instant search p95 < 100 ms; core < 150 MB idle; machine stays responsive while indexing.
**Decide:** confirm or revise performance budgets; set up the benchmark suite for CI.
