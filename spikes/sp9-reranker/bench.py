"""SP-9 spike: does a multilingual cross-encoder reranker fix hybrid fusion? (README §11, week 6)

Step 1 caches Kairo's hybrid top-N candidates per eval question (kairo-core search --json).
Step 2 reranks those candidates with each model and scores them with the eval harness metrics.

    ..\sp2-embeddings\.venv\Scripts\python.exe bench.py --data-syn DIR --data-ml DIR

Throwaway prototype. Models download to ./models (git-ignored), pinned by revision.
"""
import argparse
import json
import pathlib
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import onnxruntime as ort
from huggingface_hub import hf_hub_download
from tokenizers import Tokenizer

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "eval" / "harness"))
from run_eval import evaluate, load_dataset  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent
EXE = str(ROOT / "target" / "debug" / "kairo-core.exe")
DEPTH = 20

MODELS = [
    # MS MARCO-derived training data: check licence terms before shipping (non-commercial data).
    {"key": "mmarco-mMiniLM-L12 (118M)", "repo": "cross-encoder/mmarco-mMiniLMv2-L12-H384-v1",
     "rev": "1427fd65", "file": "onnx/model_quint8_avx2.onnx", "lic": "Apache-2.0 (MS MARCO data)"},
    {"key": "gte-multilingual-reranker-base (306M)", "repo": "onnx-community/gte-multilingual-reranker-base",
     "rev": "ee64367e", "file": "onnx/model_int8.onnx", "lic": "Apache-2.0"},
    {"key": "bge-reranker-v2-m3 (568M)", "repo": "onnx-community/bge-reranker-v2-m3-ONNX",
     "rev": "6f5ff652", "file": "onnx/model_int8.onnx", "lic": "Apache-2.0"},
]


def candidates(dataset: str, data_dir: str, mode: str) -> dict:
    cache = HERE / f"cand-{dataset}-{mode}.json"
    if cache.exists():
        return json.loads(cache.read_text(encoding="utf-8"))
    _, qs = load_dataset(ROOT / "eval" / "datasets" / dataset)

    def one(q):
        p = subprocess.run([EXE, "search", "--json", "--data", data_dir, "--mode", mode],
                           input=json.dumps({"query": q["question"], "k": DEPTH}),
                           capture_output=True, text=True, encoding="utf-8", check=True)
        return q["id"], [r["doc_id"] for r in json.loads(p.stdout)]

    with ThreadPoolExecutor(6) as ex:
        out = dict(ex.map(one, qs))
    cache.write_text(json.dumps(out), encoding="utf-8")
    return out


class Fixed:
    """Retriever that replays a precomputed ranking per question."""

    def __init__(self, by_question: dict):
        self.by_q = by_question

    def search(self, query, k):
        return [(d, 0.0) for d in self.by_q[query][:k]]


class Reranker:
    def __init__(self, m: dict, threads: int = 4):
        d = HERE / "models" / m["repo"].replace("/", "__")
        path = hf_hub_download(m["repo"], m["file"], revision=m["rev"], local_dir=d)
        tok = hf_hub_download(m["repo"], "tokenizer.json", revision=m["rev"], local_dir=d)
        so = ort.SessionOptions()
        so.intra_op_num_threads = threads
        self.s = ort.InferenceSession(path, so, providers=["CPUExecutionProvider"])
        self.inputs = {i.name for i in self.s.get_inputs()}
        self.t = Tokenizer.from_file(tok)
        self.t.enable_truncation(512)
        self.t.enable_padding()
        self.mb = pathlib.Path(path).stat().st_size / 1e6

    def scores(self, q: str, passages: list[str]) -> np.ndarray:
        enc = self.t.encode_batch([(q, p) for p in passages])
        feed = {"input_ids": np.array([e.ids for e in enc], dtype=np.int64),
                "attention_mask": np.array([e.attention_mask for e in enc], dtype=np.int64)}
        if "token_type_ids" in self.inputs:
            feed["token_type_ids"] = np.array([e.type_ids for e in enc], dtype=np.int64)
        logits = self.s.run(None, feed)[0]
        return logits.reshape(len(passages), -1)[:, 0]


def score(dataset, docs, qs, ranking_by_id):
    by_text = {q["question"]: ranking_by_id[q["id"]] for q in qs}
    r = evaluate(Fixed(by_text), qs, 10)
    o = r["overall"]
    return o["recall@5"], o["recall@10"], o["mrr"], r["temporal_newest_first"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--data-syn", required=True)
    ap.add_argument("--data-ml", required=True)
    ap.add_argument("--top", type=int, default=DEPTH, help="rerank this many candidates")
    args = ap.parse_args()
    sets = {"synthetic_v1": args.data_syn, "multilingual_v1": args.data_ml}
    rows = []
    loaded = {}
    for ds, data in sets.items():
        docs, qs = load_dataset(ROOT / "eval" / "datasets" / ds)
        for mode in ("keyword", "vector", "hybrid"):
            c = candidates(ds, data, mode)
            rows.append((ds, f"{mode} (no rerank)", *score(ds, docs, qs, c), None, None))
        hyb = candidates(ds, data, "hybrid")
        for m in MODELS:
            if m["key"] not in loaded:
                loaded[m["key"]] = Reranker(m)
            rr = loaded[m["key"]]
            out, lat = {}, []
            for q in qs:
                cand = hyb[q["id"]][: args.top]
                if not cand:
                    out[q["id"]] = []
                    continue
                t0 = time.perf_counter()
                s = rr.scores(q["question"], [docs[d][:3000] for d in cand])
                lat.append((time.perf_counter() - t0) * 1000)
                out[q["id"]] = [cand[i] for i in np.argsort(-s)] + hyb[q["id"]][args.top:]
            lat.sort()
            rows.append((ds, f"hybrid → {m['key']}", *score(ds, docs, qs, out),
                         lat[len(lat) // 2], rr.mb))
    # Collect, then write UTF-8 (the Windows console is cp1252 and cannot print "→").
    lines = [f"| Dataset | Pipeline | R@5 | R@10 | MRR | Newest-first | Rerank p50 ms ({args.top} pairs) | Model MB |",
             "|---|---|---|---|---|---|---|---|"]
    for ds, name, r5, r10, mrr, newest, p50, mb in rows:
        nf = "n/a" if newest is None else f"{newest:.0%}"
        lines.append(f"| {ds} | {name} | {r5:.1%} | {r10:.1%} | {mrr:.3f} | {nf} | "
                     f"{'' if p50 is None else f'{p50:.0f}'} | {'' if mb is None else f'{mb:.0f}'} |")
    lines.append("\nLicences: " + "; ".join(f"{m['key']}: {m['lic']}" for m in MODELS))
    text = "\n".join(lines) + "\n"
    (HERE / "results.md").write_text("# SP-9 results (raw)\n\n" + text, encoding="utf-8")
    sys.stdout.buffer.write(text.encode("utf-8"))


if __name__ == "__main__":
    main()
