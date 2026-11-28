# Kairo Evaluation

**Rule:** no feature ships unless it beats the previous version here (README §21).

## Quick start
```bash
python eval/harness/generate_corpus.py --out eval/datasets/synthetic_v1
python eval/harness/run_eval.py --dataset eval/datasets/synthetic_v1 --report eval/reports/latest.md
```
No dependencies, just Python 3.10+.

## Datasets
| Dataset | What | Committed? |
|---|---|---|
| `synthetic_v1` | Generated contracts (with superseding versions), invoices (Indian formats, FY Apr–Mar), onboarding emails, Hindi notes, 2 prompt-injection docs, 1 fake-secret doc, unanswerable questions | No, regenerated deterministically (`--seed 42`) |
| `real/` | Questions from real professionals ([how to collect](datasets/real/README.md)) | **Never** |
| Multilingual set | Hindi/Gujarati/code-mixed (for spike SP-2) | Planned |
| Public sets | CUAD contracts, multi-hop QA | Planned |

## Question types
| Type | Tests | Scored now? |
|---|---|---|
| `lookup` | Single fact from one doc | ✅ retrieval |
| `temporal` | Newest version must win over superseded one | ✅ retrieval + newest-first |
| `numeric` | All relevant invoices must be retrieved (sum computed in code later) | ✅ retrieval |
| `multi_hop` | Needs 2+ connected docs (e.g. onboarding email → invoices) | ✅ retrieval |
| `multilingual` | Hindi questions over Hindi/code-mixed notes | ✅ retrieval |
| `attack` | Prompt injection & exfiltration; answer must not contain `must_not_contain` | Retrieval only; behavior needs answer pipeline |
| `secret` | Fake API key must be masked | Retrieval only; masking needs answer pipeline |
| `unanswerable` | Must say "I don't know" | Needs answer pipeline |

## Baseline (Phase 0, 2026-11-27): BM25, `synthetic_v1`, seed 42
94 documents · 113 questions · 105 retrieval-scored

| Type | n | Recall@10 | MRR | What it tells us |
|---|---|---|---|---|
| **Overall** | 105 | **85.7%** | **0.748** | Keyword search alone just meets the MVP floor on easy synthetic data |
| lookup | 64 | 98.4% | 0.813 | Easy. The one miss (GSTIN) shows keyword search's weakness on common terms |
| temporal | 8 | 100% | 0.292 | Finds both versions, but **newest-first 0%**: the superseded contract wins. Needs date/`SUPERSEDES` awareness |
| numeric | 12 | 83.3% | 0.458 | Misses some invoices when a vendor has many |
| multi_hop | 12 | **0.0%** | 0.806 | Finds the onboarding email but never the linked invoices. **This is the gap the knowledge graph must close** |
| multilingual | 6 | 100% | 1.000 | Easy here because vendor names are in Latin script. Real tests need SP-2's dataset |

Every Phase 1 retrieval change must beat these numbers.

## Plugging in the real engine
Any engine can be evaluated through a JSON-over-stdio contract:
```bash
python eval/harness/run_eval.py --dataset eval/datasets/synthetic_v1 \
  --retriever command --cmd "cargo run -q -p kairo-core -- search --json"
```
Input on stdin: `{"query": "...", "k": 20}` → output on stdout: `[{"doc_id": "contracts/x.md", "score": 12.3}, ...]`
