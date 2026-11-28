#!/usr/bin/env python3
"""SP-2 benchmark: multilingual embedding models on CPU (ONNX Runtime).

    uv run python bench.py download            # fetch ONNX models + tokenizers into ./models
    uv run python bench.py run [--threads 4]   # benchmark all, write results.md
    uv run python bench.py one <key> <prec>    # (internal) benchmark one model, print JSON

Quality: Recall@1/@5 + MRR on eval/datasets/multilingual_v1 (alone and with the
94 synthetic_v1 docs as distractors), plus dense and hybrid (BM25+dense RRF)
Recall@10 on synthetic_v1.
Speed: chunks/s at --threads (default 4, simulating a 4-core laptop), single-query
latency, load time, memory.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import platform
import subprocess
import sys
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
MODELS = HERE / "models"
MAXLEN = 256
BATCH = int(os.environ.get("SP2_BATCH", "32"))

sys.path.insert(0, str(HERE))
from candidates import CANDIDATES as _ALL  # noqa: E402

# SP2_ONLY=e5-small (comma-separated keys) limits download/run to those models (used by CI and SP-8).
_only = {k.strip() for k in os.environ.get("SP2_ONLY", "").split(",") if k.strip()}
CANDIDATES = [c for c in _ALL if not _only or c["key"] in _only]

_spec = importlib.util.spec_from_file_location("run_eval", ROOT / "eval" / "harness" / "run_eval.py")
run_eval = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(run_eval)


def cand(key: str) -> dict:
    return next(c for c in _ALL if c["key"] == key)


# ------------------------------------------------------------------ download

def download() -> None:
    from huggingface_hub import hf_hub_download, HfApi

    api = HfApi()
    manifest = {}
    for c in CANDIDATES:
        try:
            names = {s.rfilename for s in api.model_info(c["repo"]).siblings}
        except Exception as e:  # noqa: BLE001
            print(f"skip {c['key']}: {e}")
            continue
        wanted = ["tokenizer.json", "config.json"]
        for f in c["files"].values():
            wanted += [n for n in names if n == f or n.startswith(f + "_data") or n.startswith(f + ".data")]
        if not all(f in names for f in c["files"].values()):
            print(f"skip {c['key']}: ONNX files not published")
            continue
        dest = MODELS / c["key"]
        for f in wanted:
            p = hf_hub_download(c["repo"], f, local_dir=dest)
            if p.endswith(".onnx"):
                h = hashlib.sha256(Path(p).read_bytes()).hexdigest()
                manifest[f"{c['key']}/{f}"] = h
                print(f"{c['key']}/{f}  sha256 {h[:16]}…")
    (MODELS / "sha256.json").write_text(json.dumps(manifest, indent=2))


# ------------------------------------------------------------------ embedder

class Embedder:
    def __init__(self, c: dict, precision: str, threads: int):
        import onnxruntime as ort
        from tokenizers import Tokenizer

        self.c = c
        opts = ort.SessionOptions()
        opts.intra_op_num_threads = threads
        opts.inter_op_num_threads = 1
        opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
        path = MODELS / c["key"] / c["files"][precision]
        providers = ["CPUExecutionProvider"]
        if os.environ.get("SP2_PROVIDER") == "dml":
            # DirectML (any DX12 GPU: NVIDIA/AMD/Intel). Needs these session settings.
            opts.enable_mem_pattern = False
            opts.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL
            providers = ["DmlExecutionProvider", "CPUExecutionProvider"]
        t = time.perf_counter()
        self.sess = ort.InferenceSession(str(path), opts, providers=providers)
        self.provider = self.sess.get_providers()[0]
        self.tok = Tokenizer.from_file(str(MODELS / c["key"] / "tokenizer.json"))
        self.load_s = time.perf_counter() - t
        pad_id = next((self.tok.token_to_id(t) for t in ("<pad>", "[PAD]", "<PAD>") if self.tok.token_to_id(t) is not None), 0)
        self.tok.enable_truncation(max_length=MAXLEN)
        self.tok.enable_padding(pad_id=pad_id)
        self.inputs = {i.name for i in self.sess.get_inputs()}
        self.outputs = [o.name for o in self.sess.get_outputs()]
        self.tokens_seen = 0

    def embed(self, texts: list[str], prefix: str = "", batch: int = BATCH) -> np.ndarray:
        vecs = []
        for i in range(0, len(texts), batch):
            enc = self.tok.encode_batch([prefix + t for t in texts[i:i + batch]])
            ids = np.array([e.ids for e in enc], dtype=np.int64)
            mask = np.array([e.attention_mask for e in enc], dtype=np.int64)
            self.tokens_seen += int(mask.sum())
            feed = {"input_ids": ids, "attention_mask": mask}
            if "token_type_ids" in self.inputs:
                feed["token_type_ids"] = np.zeros_like(ids)
            feed = {k: v for k, v in feed.items() if k in self.inputs}
            out = dict(zip(self.outputs, self.sess.run(None, feed)))
            if self.c["pooling"] == "sentence_embedding" and "sentence_embedding" in out:
                v = out["sentence_embedding"]
            else:
                h = out.get("last_hidden_state", next(iter(out.values())))
                if self.c["pooling"] == "cls":
                    v = h[:, 0]
                else:
                    m = mask[..., None].astype(h.dtype)
                    v = (h * m).sum(1) / np.clip(m.sum(1), 1e-9, None)
            v = v / np.clip(np.linalg.norm(v, axis=1, keepdims=True), 1e-12, None)
            vecs.append(v.astype(np.float32))
        return np.vstack(vecs)


# ------------------------------------------------------------------ eval helpers

def rank_dense(qv: np.ndarray, dv: np.ndarray, ids: list[str], k: int) -> list[list[str]]:
    sims = qv @ dv.T
    top = np.argsort(-sims, axis=1)[:, :k]
    return [[ids[j] for j in row] for row in top]


def rrf(*rankings: list[str], k: int = 60) -> list[str]:
    score: dict[str, float] = {}
    for r in rankings:
        for i, d in enumerate(r):
            score[d] = score.get(d, 0) + 1 / (k + i + 1)
    return sorted(score, key=lambda d: -score[d])


def recall(qs, ranked, k):
    return float(np.mean([run_eval.groups_hit(q["source_groups"], r, k) for q, r in zip(qs, ranked)]))


def mrr(qs, ranked):
    return float(np.mean([run_eval.reciprocal_rank(q["source_groups"], r) for q, r in zip(qs, ranked)]))


# ------------------------------------------------------------------ one model

def bench_one(key: str, precision: str, threads: int) -> dict:
    import psutil

    proc = psutil.Process()
    rss0 = proc.memory_info().rss
    c = cand(key)
    emb = Embedder(c, precision, threads)
    rss_loaded = proc.memory_info().rss
    qp, dp = c["query_prefix"], c["doc_prefix"]
    res = {"key": key, "precision": precision, "params": c["params"], "threads": threads,
           "load_s": emb.load_s, "provider": emb.provider}

    # Multilingual quality
    m_docs, m_qs = run_eval.load_dataset(ROOT / "eval/datasets/multilingual_v1")
    s_docs, s_qs = run_eval.load_dataset(ROOT / "eval/datasets/synthetic_v1")
    m_ids = list(m_docs)
    m_dv = emb.embed([m_docs[i] for i in m_ids], dp)
    m_qv = emb.embed([q["question"] for q in m_qs], qp)
    ranked = rank_dense(m_qv, m_dv, m_ids, 10)
    res["ml_r1"], res["ml_r5"], res["ml_mrr"] = recall(m_qs, ranked, 1), recall(m_qs, ranked, 5), mrr(m_qs, ranked)
    for cat in ("same_en", "same_hi", "same_gu", "cross", "hinglish"):
        sel = [i for i, q in enumerate(m_qs) if q["category"] == cat]
        res[f"ml_r1_{cat}"] = recall([m_qs[i] for i in sel], [ranked[i] for i in sel], 1)

    # Multilingual with synthetic docs as distractors (124 docs)
    s_ids = list(s_docs)
    s_dv = emb.embed([s_docs[i] for i in s_ids], dp)
    all_ids = m_ids + [f"syn/{i}" for i in s_ids]
    all_dv = np.vstack([m_dv, s_dv])
    ranked_d = rank_dense(m_qv, all_dv, all_ids, 10)
    res["mlx_r1"], res["mlx_r5"] = recall(m_qs, ranked_d, 1), recall(m_qs, ranked_d, 5)

    # Synthetic (English business docs): dense and hybrid
    s_qs = [q for q in s_qs if q["source_groups"]]
    s_qv = emb.embed([q["question"] for q in s_qs], qp)
    dense = rank_dense(s_qv, s_dv, s_ids, 20)
    bm25 = run_eval.BM25(s_docs)
    hybrid = [rrf([d for d, _ in bm25.search(q["question"], 20)], dr)[:20] for q, dr in zip(s_qs, dense)]
    res["syn_dense_r10"], res["syn_hybrid_r10"] = recall(s_qs, dense, 10), recall(s_qs, hybrid, 10)
    mh = [i for i, q in enumerate(s_qs) if q["type"] == "multi_hop"]
    res["syn_hybrid_r10_multihop"] = recall([s_qs[i] for i in mh], [hybrid[i] for i in mh], 10)

    # Throughput: 256 chunks of ~MAXLEN tokens, mixed languages
    filler = " ".join(list(s_docs.values())[:40]) + " " + " ".join(m_docs.values())
    words = filler.split()
    chunks = [" ".join(words[(i * 37) % len(words):][:220] or words[:220]) for i in range(256)]
    emb.embed(chunks[:BATCH], dp)  # warm-up
    emb.tokens_seen = 0
    t = time.perf_counter()
    emb.embed(chunks, dp)
    el = time.perf_counter() - t
    res["chunks_per_s"] = len(chunks) / el
    res["avg_tokens_per_chunk"] = emb.tokens_seen / len(chunks)
    res["rss_peak_mb"] = (proc.memory_info().rss - rss0) / 2**20
    res["rss_loaded_mb"] = (rss_loaded - rss0) / 2**20

    # Single-query latency (instant lane)
    lat = []
    for q in m_qs + s_qs[:40]:
        t = time.perf_counter()
        emb.embed([q["question"]], qp, batch=1)
        lat.append((time.perf_counter() - t) * 1000)
    lat.sort()
    res["q_p50_ms"], res["q_p95_ms"] = lat[len(lat) // 2], lat[int(len(lat) * 0.95)]
    res["file_mb"] = (MODELS / key / c["files"][precision]).stat().st_size / 1e6
    return res


# ------------------------------------------------------------------ driver

def cpu_name() -> str:
    try:
        out = subprocess.run(["powershell", "-NoProfile", "-Command", "(Get-CimInstance Win32_Processor).Name"],
                             capture_output=True, text=True, timeout=20).stdout.strip()
        return out or platform.processor()
    except Exception:  # noqa: BLE001
        return platform.processor()


def run_all(threads: int) -> None:
    rows = []
    for c in CANDIDATES:
        for prec in c["files"]:
            if not (MODELS / c["key"] / c["files"][prec]).exists():
                continue
            print(f"benchmarking {c['key']} {prec} ...", flush=True)
            p = subprocess.run([sys.executable, __file__, "one", c["key"], prec, str(threads)],
                               capture_output=True, text=True, encoding="utf-8")
            line = (p.stdout.strip().splitlines() or [""])[-1]
            try:
                rows.append(json.loads(line))
            except json.JSONDecodeError:
                print(f"  FAILED: {p.stderr.strip()[-600:]}")
    pct = lambda x: f"{x * 100:.0f}%"
    out = [f"# SP-2 results\n\nCPU: {cpu_name()} · ONNX Runtime CPU · intra-op threads = {threads} · max {MAXLEN} tokens · batch {BATCH}\n",
           "## Quality\n",
           "| Model | Prec | Multilingual R@1 | R@5 | MRR | R@1 with 94 distractors | same-en | same-hi | same-gu | cross-lang | Hinglish | Synthetic dense R@10 | Hybrid R@10 | Hybrid multi-hop |",
           "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for r in rows:
        out.append(f"| {r['key']} ({r['params']}) | {r['precision']} | {pct(r['ml_r1'])} | {pct(r['ml_r5'])} | {r['ml_mrr']:.3f} | {pct(r['mlx_r1'])} | "
                   f"{pct(r['ml_r1_same_en'])} | {pct(r['ml_r1_same_hi'])} | {pct(r['ml_r1_same_gu'])} | {pct(r['ml_r1_cross'])} | {pct(r['ml_r1_hinglish'])} | "
                   f"{pct(r['syn_dense_r10'])} | {pct(r['syn_hybrid_r10'])} | {pct(r['syn_hybrid_r10_multihop'])} |")
    out += ["\n## Speed & size\n",
            "| Model | Prec | File MB | Load s | Chunks/s | Avg tokens/chunk | Query p50 ms | Query p95 ms | RAM (loaded) MB | RAM (peak) MB |",
            "|---|---|---|---|---|---|---|---|---|---|"]
    for r in rows:
        out.append(f"| {r['key']} | {r['precision']} | {r['file_mb']:.0f} | {r['load_s']:.2f} | {r['chunks_per_s']:.0f} | {r['avg_tokens_per_chunk']:.0f} | "
                   f"{r['q_p50_ms']:.1f} | {r['q_p95_ms']:.1f} | {r['rss_loaded_mb']:.0f} | {r['rss_peak_mb']:.0f} |")
    out.append(f"\nBM25 baseline on multilingual_v1: Recall@5 35%, Recall@10 36.7%, MRR 0.279.")
    (HERE / "results.md").write_text("\n".join(out) + "\n", encoding="utf-8")
    (HERE / "results.json").write_text(json.dumps(rows, indent=2), encoding="utf-8")
    print("\n".join(out))


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "run"
    if cmd == "download":
        download()
    elif cmd == "one":
        print(json.dumps(bench_one(sys.argv[2], sys.argv[3], int(sys.argv[4]))))
    else:
        th = int(sys.argv[sys.argv.index("--threads") + 1]) if "--threads" in sys.argv else 4
        run_all(th)
