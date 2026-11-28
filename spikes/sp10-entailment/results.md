# SP-10 results (raw)

Pairs: 87 (33 supported, 54 not supported; last 6 are Hindi claim / English passage)

| Model | Size MB | Accuracy @0.5 | Supported kept | Unsupported caught | Changed-number caught | Hindi pairs | p50 ms/pair |
|---|---|---|---|---|---|---|---|
| multilingual-MiniLMv2-L6-mnli-xnli | 428 | 77% | 45% | 96% | 90% | 67% | 10 |
| mDeBERTa-v3-base-xnli (int8) | 339 | 64% | 39% | 80% | 57% | 67% | 46 |
