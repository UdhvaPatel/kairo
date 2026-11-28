# ADR-0012: Hybrid retrieval, vector store and reranking (week 6, SP-9)

- **Status:** Accepted
- **Date:** 2026-11-28
- **Related:** README §10, §11, §21; ADR-0005 (embedding model), ADR-0009 (encryption), ADR-0011 (low-end performance); spike `spikes/sp9-reranker/`

## Context
Week 5 shipped keyword-only search (Recall@10 88.6% on `synthetic_v1`, but **36.7% on `multilingual_v1`**, which was written to defeat keyword search). Week 6 adds meaning-based search. Open questions:
1. How do we store vectors so they're encrypted, deletable and fast enough without an ANN library?
2. How do we fuse keyword and vector rankings?
3. Is a cross-encoder reranker worth its cost, and which one?

## Decisions

### 1. Embeddings in Rust (`kairo-embed`)
- `multilingual-e5-small` int8 through ONNX Runtime (`ort` 2.0.0-rc.10, CPU, statically linked; ort-sys downloads its pinned, hash-checked binaries at build time). `query:`/`passage:` prefixes, mean pooling, L2 normalisation; max 512 tokens (chunks are ~2400 chars).
- **Model files are pinned by revision and SHA-256** in `config/models.json` and **verified on every open**, so a swapped model file is refused before ONNX Runtime parses it. `scripts/fetch_models.py` downloads and verifies them. Models are never committed.
- The int8 model quantises activations per batch, so the same text embedded in different batches differs slightly (cosine 0.997, the same figure SP-2 measured between fp32 and int8). This doesn't affect retrieval.

### 2. Encrypted int8 vector store (`kairo-vectors`)
- Per-vector symmetric int8 quantisation; exact brute-force dot product. ADR-0011 measured 5.6 ms per 100k vectors on 2 E-cores, so **no ANN index** is needed at our scale. ANN is revisited past ~1M chunks.
- Append-only **segments**, each `magic || nonce || XChaCha20-Poly1305(ops)` with magic + segment number as associated data: no plaintext chunk ids on disk, and segments can't be edited, renamed or reordered undetected. Key = HKDF(master, "kairo/vectors/int8/v1").
- Deleting a document hides its vectors at once. **Compaction** rewrites live vectors and removes old segments whenever files were deleted (same rule as the keyword index purge), so deleted content leaves no vector on disk.
- **Deep lane:** `embed_pending` embeds chunks without a current vector. Vectors are committed *before* the store marks chunks embedded, so a crash can only cause re-embedding. Chunks flagged `secret` are embedded **with secrets masked**, so no vector encodes a secret.

### 3. Hybrid fusion: RRF (k = 60), equal weights
| `synthetic_v1` | R@5 | R@10 | MRR |
|---|---|---|---|
| keyword | 78.1% | 88.6% | 0.755 |
| vector | 75.2% | 85.7% | 0.718 |
| **hybrid (RRF)** | **79.0%** | **89.5%** | **0.792** |

| `multilingual_v1` | R@5 | R@10 | MRR |
|---|---|---|---|
| keyword | 35.0% | 36.7% | 0.277 |
| vector | 98.3% | 100% | 0.904 |
| hybrid (RRF) | 71.7% | 100% | 0.547 |

Fusion is the best default on the English set but hurts the cross-language set: RRF rewards documents found by both lists, and for cross-language queries the right document is often missing from the keyword list. Lowering the keyword weight to 0.5 barely helped (MRR 0.547 → 0.564), so we keep equal weights and don't tune to a 60-question set. **The reranker is what resolves disagreements** (below).

### 4. Reranker: `gte-multilingual-reranker-base` int8, opt-in (`--rerank`, top 10)
SP-9 reranked the hybrid top 20 (whole documents) on CPU, 4 threads:

| Model | Licence | Synthetic MRR | Multilingual MRR | Newest-first | p50 per query (20 pairs) | Size |
|---|---|---|---|---|---|---|
| none (hybrid) | n/a | 0.790 | 0.547 | 38% | n/a | n/a |
| mmarco-mMiniLMv2-L12 | Apache-2.0, **trained on MS MARCO (non-commercial data terms)** | 0.938 | 0.882 | 50% | 132–640 ms | 119 MB |
| **gte-multilingual-reranker-base** | **Apache-2.0** | **0.937** | **0.975** | 12% | 301–1740 ms | 341 MB |
| bge-reranker-v2-m3 | Apache-2.0 | 0.967 | 1.000 | 62% | 722–3861 ms | 571 MB |
| jina-reranker-v2-multilingual | **CC-BY-NC** | excluded | | | | |

In Rust (`kairo-embed::Reranker`, reranking the top 10 *chunks*): **synthetic MRR 0.936, R@5 89.5%; multilingual MRR 0.992, R@5 100%.**

- **gte** has the best quality for its cost with a clean licence. **bge** is the "high quality" option for GPU machines later.
- The reranker is **opt-in** for instant search (one extra model load, ~2.3 s in a one-shot CLI process; ~0.3 s per query once a daemon keeps it loaded). It becomes the **default step in the answer lane** (week 7), where generation dominates latency anyway.
- No reranker fixes "newest version first" (gte: 12%). That needs date awareness and `SUPERSEDES` edges (Phases 3–4), not ranking.

### 5. Presentation
- RRF scores (~0.03) mean nothing to people. Results show **why** they matched: "matches words + meaning", "matches words", "similar meaning" or "weak match".
  - Only **strong** signals count. Mere presence means nothing: in a small folder nearly every file shares a common word with the question, and the vector list ranks every file. Strong keyword = top 2k and BM25 ≥ 60% of the best. Strong vector = top 2k and cosine within 0.04 of the best. The cutoff is 2k because DOCX + PDF copies each take a rank.
  - A folded group is labelled by its strongest copy. These thresholds affect labels only, never ranking. They were checked on one real folder (33 job-application files), so they're heuristics to revisit with real users.
- **Near-duplicates fold** into one result ("also as: X.pdf"): same folder and file name with ≥ 50% shared 3-word phrases, or ≥ 95% shared phrases in any two files. Versions of a contract stay apart. The **editable original (DOCX/PPTX/XLSX/text) is always the one shown**, whichever copy ranked higher. The eval JSON lists folded files after their primary, and recall is unchanged.

## Consequences
- ✅ Multilingual and paraphrased questions work: multilingual R@10 36.7% → 100%, MRR 0.277 → 0.992 with rerank.
- ✅ Everything stays encrypted and completely deletable, with no new network access at runtime.
- ⚠️ Vector search always returns nearest neighbours, so "no results" no longer happens. Abstention ("I don't know") must come from the answer lane (week 7), not from retrieval.
- ⚠️ One-shot CLI start-up is ~1 s (model load + hash check) and ~3.5 s with `--rerank`. The per-user daemon (ADR-0008) loads models once.
- ⚠️ A process can't open the keyword index while another process commits to it (Windows can't replace memory-mapped files). This is acceptable because the daemon is the only writer (ADR-0008). Concurrent readers are fixed (see below).
- 🐞 Found and fixed: `EncDir` didn't delegate Tantivy's `acquire_lock`, so concurrent searches failed with "Access is denied" on Windows. It now uses the mmap directory's OS file locks, with a regression test that fails without the fix.
- 📏 Small eval sets: one question = 0.95 points on synthetic and 1.7 on multilingual. Real-user questions (P13) must confirm all of this.
