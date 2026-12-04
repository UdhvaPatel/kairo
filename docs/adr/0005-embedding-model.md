# ADR-0005: multilingual-e5-small (int8 on CPU, fp32 on GPU) as the default embedding model

- **Status:** Accepted (spike SP-2). Speed target revised
- **Date:** 2026-11-27
- **Related:** README §9.3, §13.1, §19; backlog S13; `config/models.yaml`; spike `spikes/sp2-embeddings/` (full tables in `results.md`)

## Context
Kairo needs a local embedding model that works in English, Hindi, Gujarati, cross-language and Hinglish, runs on laptop CPUs, and ships as ONNX (no pickle). The README assumed bge-m3 class quality and a target of **≥ 200 chunks/s on a 4-core laptop CPU**.

## Method
- **Datasets:** new `eval/datasets/multilingual_v1` (30 docs in EN/HI/GU, 60 queries: same-language paraphrases, cross-language, Hinglish; written to avoid keyword overlap, so BM25 scores only 36.7% R@10) and `synthetic_v1` (English business docs; dense and hybrid BM25+dense RRF)
- **Candidates (ONNX from Hugging Face, sha256 recorded):** multilingual-e5-small (118M; fp32 and int8), paraphrase-multilingual-MiniLM-L12 (118M), multilingual-e5-base (278M), EmbeddingGemma-300m (308M), bge-m3 (568M); all int8. granite-embedding-107m-multilingual dropped (no ONNX published)
- **Machine:** i7-12650H laptop, RTX 3050 Laptop 4 GB, Windows 11; ONNX Runtime (same C++ engine Kairo's Rust `ort` uses); 249-token chunks

## Evidence

| Model (int8 unless noted) | Multilingual R@1 | R@5 | Cross-lang R@1 | Hinglish R@1 | CPU chunks/s (4 thr) | Query p50 (CPU) | File |
|---|---|---|---|---|---|---|---|
| **e5-small** | **92%** | **98%** | 88% | 80% | **33** | **3.6 ms** | 118 MB |
| e5-small fp32 | 92% | 98% | 88% | 80% | 18 | 5.3 ms | 470 MB |
| MiniLM-L12 | 75% | 92% | 88% | 60% | 36 | 3.4 ms | 118 MB |
| e5-base | 92% | 100% | 88% | 100% | 14 | 7.7 ms | 279 MB |
| EmbeddingGemma-300m | 100% | 100% | 100% | 100% | 4 | 120 ms | 309 MB |
| bge-m3 | 100% | 100% | 100% | 100% | 4 | 22 ms | 570 MB |

Other findings:
- **int8 costs no accuracy** for e5-small (92% vs 92%) and is ~1.8× faster than fp32 on CPU
- **More CPU threads don't help:** 4 → 33, 8 → 36, 16 → 34 chunks/s
- **GPU (DirectML, RTX 3050):** e5-small **fp32, batch 64 → 95 chunks/s** (~3× CPU). int8 is *slower* on DirectML (ops fall back to CPU). Single queries are slower on GPU (47 ms) than CPU (3.6 ms)
- **fp32 and int8 vectors are interchangeable** (cosine 0.997; GPU-indexed fp32 docs + CPU int8 queries keep R@1 92%)
- **Hybrid search (BM25 + e5-small) on English business docs:** R@10 88% vs BM25 85.7%. Small gain in English, **huge gain in multilingual (92% R@1 vs ~35% BM25 R@5)**
- **Multi-hop stays at 0–8%** with every model. Embeddings don't solve it; confirms the knowledge graph is needed

### The 200 chunks/s target was wrong
A transformer encoder on CPU costs roughly the same per token for every model in this class. No candidate came close to 200 chunks/s (the fastest was 36). The target came from an estimate, not a measurement.

## Decision
1. **Default model: `multilingual-e5-small`**, int8 ONNX (118 MB, sha256 `f80102d3…c193`), 384-dim, prefixes `query: ` / `passage: `.
2. **Queries are always embedded on CPU** (3.6 ms p50; fits the instant lane).
3. **Bulk indexing uses the GPU when available** (DirectML, fp32 variant, batch 64; optional 470 MB download), otherwise CPU int8 (4 threads, leaves cores for the user).
4. **Keyword index first, embeddings second:** Tantivy indexing makes everything searchable immediately; embeddings fill in by priority (README §9.2) under the resource governor.
5. **Revised speed targets** (README §19): CPU ≥ 30 chunks/s on 4 threads, GPU ≥ 80 chunks/s. For a typical 10k-file corpus (~100k chunks): ~55 min CPU, ~18 min GPU, in the background after keyword search is already working.
6. bge-m3 / EmbeddingGemma are **not** defaults (8× slower). Revisit a "Pro quality" option once SP-1 tests CUDA/fp16 GPU paths.
7. Vectors store `embedding_model_id` (README §9.3), so the model can be upgraded later via background re-embedding.
8. Desktop indexing captures pending vector ids once per folder run and processes that snapshot in small batches, rather than rescanning the full backlog after each batch. The UI estimates remaining time from this run's observed throughput and labels it as an estimate.

## Consequences
- ✅ Strong multilingual search (incl. cross-language & Hinglish) in a 118 MB model with 3.6 ms queries
- ⚠️ Embedding is the slowest part of indexing. Mitigations: keyword-first, priority queue, GPU when present, skip unchanged chunks
- ⚠️ Small eval sets (60/105 questions). **The Hindi/Gujarati text was written by Claude and should be reviewed by native speakers**, and real multilingual questions added (manual_steps Step 9)
- 🔁 **Follow-ups:**
  - Evaluate **static embeddings** (Model2Vec-style multilingual) as an ultra-fast first pass (100×+ faster, lower quality), upgraded by e5-small later
  - Test chunk size 512 vs 256 on cost and quality
  - Repeat speed on the cheap reference laptop (SP-8) and with Rust `ort` (should match Python ORT)
  - fp16 model on GPU, and CUDA EP vs DirectML (with SP-1)
