"""Candidate models for SP-2. Only ONNX files are downloaded (never pickle)."""

CANDIDATES = [
    {
        "key": "e5-small",
        "repo": "Xenova/multilingual-e5-small",
        "params": "118M",
        "files": {"fp32": "onnx/model.onnx", "int8": "onnx/model_quantized.onnx"},
        "pooling": "mean",
        "query_prefix": "query: ",
        "doc_prefix": "passage: ",
    },
    {
        "key": "minilm-l12",
        "repo": "Xenova/paraphrase-multilingual-MiniLM-L12-v2",
        "params": "118M",
        "files": {"int8": "onnx/model_quantized.onnx"},
        "pooling": "mean",
        "query_prefix": "",
        "doc_prefix": "",
    },
    {
        "key": "e5-base",
        "repo": "Xenova/multilingual-e5-base",
        "params": "278M",
        "files": {"int8": "onnx/model_quantized.onnx"},
        "pooling": "mean",
        "query_prefix": "query: ",
        "doc_prefix": "passage: ",
    },
    # granite-embedding-107m-multilingual: dropped, no ONNX export published (2026-11).
    {
        "key": "embeddinggemma-300m",
        "repo": "onnx-community/embeddinggemma-300m-ONNX",
        "params": "308M",
        "files": {"int8": "onnx/model_quantized.onnx"},
        "pooling": "sentence_embedding",
        "query_prefix": "task: search result | query: ",
        "doc_prefix": "title: none | text: ",
    },
    {
        "key": "bge-m3",
        "repo": "Xenova/bge-m3",
        "params": "568M",
        "files": {"int8": "onnx/model_quantized.onnx"},
        "pooling": "cls",
        "query_prefix": "",
        "doc_prefix": "",
    },
]
