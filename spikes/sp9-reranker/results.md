# SP-9 results (raw)

| Dataset | Pipeline | R@5 | R@10 | MRR | Newest-first | Rerank p50 ms (20 pairs) | Model MB |
|---|---|---|---|---|---|---|---|
| synthetic_v1 | keyword (no rerank) | 78.1% | 88.6% | 0.755 | 0% |  |  |
| synthetic_v1 | vector (no rerank) | 75.2% | 85.7% | 0.716 | 38% |  |  |
| synthetic_v1 | hybrid (no rerank) | 79.0% | 89.5% | 0.790 | 38% |  |  |
| synthetic_v1 | hybrid → mmarco-mMiniLM-L12 (118M) | 88.6% | 88.6% | 0.938 | 50% | 640 | 119 |
| synthetic_v1 | hybrid → gte-multilingual-reranker-base (306M) | 87.6% | 88.6% | 0.937 | 12% | 1740 | 341 |
| synthetic_v1 | hybrid → bge-reranker-v2-m3 (568M) | 89.5% | 89.5% | 0.967 | 62% | 3861 | 571 |
| multilingual_v1 | keyword (no rerank) | 35.0% | 36.7% | 0.277 | n/a |  |  |
| multilingual_v1 | vector (no rerank) | 98.3% | 100.0% | 0.904 | n/a |  |  |
| multilingual_v1 | hybrid (no rerank) | 71.7% | 100.0% | 0.547 | n/a |  |  |
| multilingual_v1 | hybrid → mmarco-mMiniLM-L12 (118M) | 96.7% | 98.3% | 0.882 | n/a | 132 | 119 |
| multilingual_v1 | hybrid → gte-multilingual-reranker-base (306M) | 100.0% | 100.0% | 0.975 | n/a | 301 | 341 |
| multilingual_v1 | hybrid → bge-reranker-v2-m3 (568M) | 100.0% | 100.0% | 1.000 | n/a | 722 | 571 |

Licences: mmarco-mMiniLM-L12 (118M): Apache-2.0 (MS MARCO data); gte-multilingual-reranker-base (306M): Apache-2.0; bge-reranker-v2-m3 (568M): Apache-2.0
