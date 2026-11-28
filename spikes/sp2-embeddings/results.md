# SP-2 results

CPU: 12th Gen Intel(R) Core(TM) i7-12650H · ONNX Runtime CPU · intra-op threads = 4 · max 256 tokens · batch 32

## Quality

| Model | Prec | Multilingual R@1 | R@5 | MRR | R@1 with 94 distractors | same-en | same-hi | same-gu | cross-lang | Hinglish | Synthetic dense R@10 | Hybrid R@10 | Hybrid multi-hop |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e5-small (118M) | fp32 | 92% | 98% | 0.947 | 88% | 100% | 90% | 100% | 88% | 80% | 83% | 87% | 0% |
| e5-small (118M) | int8 | 92% | 98% | 0.945 | 87% | 100% | 90% | 100% | 88% | 80% | 81% | 88% | 0% |
| minilm-l12 (118M) | int8 | 75% | 92% | 0.830 | 70% | 70% | 60% | 70% | 88% | 60% | 70% | 89% | 0% |
| e5-base (278M) | int8 | 92% | 100% | 0.951 | 88% | 100% | 100% | 80% | 88% | 100% | 82% | 86% | 0% |
| embeddinggemma-300m (308M) | int8 | 100% | 100% | 1.000 | 100% | 100% | 100% | 100% | 100% | 100% | 87% | 88% | 8% |
| bge-m3 (568M) | int8 | 100% | 100% | 1.000 | 100% | 100% | 100% | 100% | 100% | 100% | 83% | 89% | 8% |

## Speed & size

| Model | Prec | File MB | Load s | Chunks/s | Avg tokens/chunk | Query p50 ms | Query p95 ms | RAM (loaded) MB | RAM (peak) MB |
|---|---|---|---|---|---|---|---|---|---|
| e5-small | fp32 | 470 | 1.24 | 18 | 249 | 5.3 | 6.5 | 729 | 1207 |
| e5-small | int8 | 118 | 0.68 | 33 | 249 | 3.6 | 4.6 | 396 | 895 |
| minilm-l12 | int8 | 118 | 0.70 | 36 | 249 | 3.4 | 4.5 | 395 | 892 |
| e5-base | int8 | 279 | 0.91 | 14 | 249 | 7.7 | 9.3 | 549 | 911 |
| embeddinggemma-300m | int8 | 309 (external data file) | 1.21 | 4 | 249 | 120.1 | 133.2 | 107 | 1798 |
| bge-m3 | int8 | 570 | 1.39 | 4 | 249 | 22.3 | 32.5 | 833 | 1325 |

BM25 baseline on multilingual_v1: Recall@5 35%, Recall@10 36.7%, MRR 0.279.

Note: RAM columns include the ONNX Runtime library itself (measured from before `import onnxruntime`).
Quality is measured on small sets (60 multilingual / 105 synthetic questions): a difference of 8 points on multilingual R@1 = 5 questions.

## CPU thread scaling (e5-small int8, batch 32)
| Threads | Chunks/s | Query p50 |
|---|---|---|
| 4 | 33 | 3.6 ms |
| 8 | 36 | 3.7 ms |
| 16 | 34 | 5.6 ms |

## GPU via DirectML (RTX 3050 Laptop, onnxruntime-directml)
| Model | Prec | Batch | Chunks/s | Query p50 | Multilingual R@1 |
|---|---|---|---|---|---|
| e5-small | fp32 | 32 | 86 | 47 ms | 92% |
| e5-small | fp32 | **64** | **95** | n/a | n/a |
| e5-small | fp32 | 128 | 52 | n/a | n/a |
| e5-small | int8 | 32 | 68 | 123 ms | 90% |
| e5-base | int8 | 32 | 31 | 125 ms | 90% |
| bge-m3 | int8 | 32 | 6 | 272 ms | 100% |

int8 models are slower on DirectML (quantized ops fall back to CPU). Single queries are slower on GPU than CPU (dispatch overhead).

## fp32 (GPU) and int8 (CPU) vectors are interchangeable (e5-small)
- Doc-vector cosine fp32 vs int8: mean 0.9968, min 0.9953
- fp32 docs + int8 queries: R@1 92%, R@5 97% (same as all-fp32 / all-int8)
