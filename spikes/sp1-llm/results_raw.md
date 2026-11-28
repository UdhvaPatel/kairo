### 3B | CUDA | RTX 3050 | all layers
| model                          |       size |     params | backend    | ngl |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | --: | --------------: | -------------------: |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | CUDA       |  99 |           pp512 |     2516.74 ± 245.78 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | CUDA       |  99 |          pp1500 |       2397.94 ± 2.09 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | CUDA       |  99 |           tg128 |         49.76 ± 4.46 |

### 3B | Vulkan | RTX 3050 | all layers
| model                          |       size |     params | backend    | ngl | dev          |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | --: | ------------ | --------------: | -------------------: |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | Vulkan     |  99 | Vulkan0      |           pp512 |      2488.19 ± 59.32 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | Vulkan     |  99 | Vulkan0      |          pp1500 |        419.41 ± 2.03 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | Vulkan     |  99 | Vulkan0      |           tg128 |         53.07 ± 0.38 |

### 3B | Vulkan | Intel UHD iGPU | all layers
| model                          |       size |     params | backend    | ngl | dev          |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | --: | ------------ | --------------: | -------------------: |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | Vulkan     |  99 | Vulkan1      |           pp512 |        172.44 ± 0.96 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | Vulkan     |  99 | Vulkan1      |          pp1500 |        148.55 ± 2.94 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | Vulkan     |  99 | Vulkan1      |           tg128 |         13.27 ± 0.01 |

### 3B | CPU only | 6 threads
| model                          |       size |     params | backend    | threads |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | ------: | --------------: | -------------------: |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | CPU        |       6 |           pp512 |         66.46 ± 0.03 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | CPU        |       6 |          pp1500 |         64.87 ± 1.27 |
| llama 3B Q4_K - Medium         |   1.87 GiB |     3.21 B | CPU        |       6 |           tg128 |         16.39 ± 0.09 |

### 7B | CUDA | RTX 3050 | 20 of 28 layers
| model                          |       size |     params | backend    | ngl |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | --: | --------------: | -------------------: |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | CUDA       |  20 |           pp512 |        160.42 ± 0.03 |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | CUDA       |  20 |          pp1500 |        177.44 ± 3.20 |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | CUDA       |  20 |           tg128 |         15.95 ± 0.45 |

### 7B | Vulkan | RTX 3050 | 20 of 28 layers
| model                          |       size |     params | backend    | ngl | dev          |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | --: | ------------ | --------------: | -------------------: |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | Vulkan     |  20 | Vulkan0      |           pp512 |        162.24 ± 2.67 |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | Vulkan     |  20 | Vulkan0      |          pp1500 |        154.07 ± 6.65 |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | Vulkan     |  20 | Vulkan0      |           tg128 |          4.89 ± 0.01 |

### 7B | CPU only | 6 threads
| model                          |       size |     params | backend    | threads |            test |                  t/s |
| ------------------------------ | ---------: | ---------: | ---------- | ------: | --------------: | -------------------: |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | CPU        |       6 |           pp512 |         32.69 ± 0.14 |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | CPU        |       6 |          pp1500 |         32.90 ± 0.88 |
| qwen2 7B Q4_K - Medium         |   4.36 GiB |     7.62 B | CPU        |       6 |           tg128 |          8.36 ± 0.03 |

