#!/usr/bin/env python3
"""Kairo evaluation harness.

Measures retrieval quality on a dataset produced by generate_corpus.py (or a
real dataset in the same format). Answer-level metrics (correctness,
faithfulness, abstention, attack and secret handling) need the answer pipeline;
they are reported as "not measured" until it exists.

Retrievers:
  bm25     Built-in pure-Python BM25 baseline (no dependencies).
  command  Any external engine. For each question the command receives JSON
           {"query": str, "k": int} on stdin and must print a JSON list of
           {"doc_id": str, "score": float} (doc_id = path relative to docs/).
           Example: --retriever command --cmd "kairo-core search --json"

Usage:
    python eval/harness/run_eval.py --dataset eval/datasets/synthetic_v1 \
        --report eval/reports/latest.md
"""

from __future__ import annotations

import argparse
import json
import math
import re
import shlex
import subprocess
import sys
import time
from collections import Counter, defaultdict
from pathlib import Path

RETRIEVAL_TYPES = {"lookup", "temporal", "numeric", "multi_hop", "multilingual", "attack", "secret"}
ANSWER_ONLY_TYPES = {"unanswerable"}
TOKEN_RE = re.compile(r"[\wऀ-ॿ઀-૿]+", re.UNICODE)  # + Devanagari, Gujarati


def tokenize(text: str) -> list[str]:
    return [t.lower() for t in TOKEN_RE.findall(text)]


class BM25:
    """Document-level BM25 (Okapi). Good enough as a Phase 0 baseline."""

    def __init__(self, docs: dict[str, str], k1: float = 1.5, b: float = 0.75):
        self.k1, self.b = k1, b
        self.ids = list(docs)
        self.tfs = [Counter(tokenize(docs[i])) for i in self.ids]
        self.lens = [sum(tf.values()) for tf in self.tfs]
        self.avg = sum(self.lens) / max(len(self.lens), 1)
        df: Counter = Counter()
        for tf in self.tfs:
            df.update(tf.keys())
        n = len(self.ids)
        self.idf = {t: math.log(1 + (n - f + 0.5) / (f + 0.5)) for t, f in df.items()}

    def search(self, query: str, k: int) -> list[tuple[str, float]]:
        q = tokenize(query)
        scored = []
        for i, tf in enumerate(self.tfs):
            s = 0.0
            for t in q:
                f = tf.get(t)
                if f:
                    s += self.idf[t] * f * (self.k1 + 1) / (
                        f + self.k1 * (1 - self.b + self.b * self.lens[i] / self.avg))
            if s > 0:
                scored.append((self.ids[i], s))
        scored.sort(key=lambda x: -x[1])
        return scored[:k]


class CommandRetriever:
    def __init__(self, cmd: str):
        self.argv = shlex.split(cmd)

    def search(self, query: str, k: int) -> list[tuple[str, float]]:
        proc = subprocess.run(self.argv, input=json.dumps({"query": query, "k": k}),
                              capture_output=True, text=True, encoding="utf-8", timeout=60)
        if proc.returncode != 0:
            raise RuntimeError(f"retriever failed ({proc.returncode}): {proc.stderr.strip()}")
        return [(r["doc_id"], float(r.get("score", 0.0))) for r in json.loads(proc.stdout)]


def load_dataset(path: Path) -> tuple[dict[str, str], list[dict]]:
    docs_dir = path / "docs"
    # Binary formats (PDF, DOCX, ...) are read as garbage text: only the BM25 baseline uses
    # this, and it is meant for the plain-text synthetic sets.
    docs = {p.relative_to(docs_dir).as_posix(): p.read_text(encoding="utf-8", errors="replace")
            for p in sorted(docs_dir.rglob("*")) if p.is_file()}
    questions = [json.loads(line) for line in (path / "questions.jsonl").read_text(encoding="utf-8").splitlines()
                 if line.strip()]
    return docs, questions


def groups_hit(groups: list[list[str]], ranked: list[str], k: int) -> bool:
    top = set(ranked[:k])
    return all(any(d in top for d in g) for g in groups)


def reciprocal_rank(groups: list[list[str]], ranked: list[str]) -> float:
    relevant = {d for g in groups for d in g}
    for i, d in enumerate(ranked, 1):
        if d in relevant:
            return 1.0 / i
    return 0.0


def evaluate(retriever, questions: list[dict], k_max: int) -> dict:
    per_type: dict[str, dict] = defaultdict(lambda: defaultdict(float))
    failures = []
    latencies = []
    temporal_total = temporal_ok = 0

    for q in questions:
        if q["type"] not in RETRIEVAL_TYPES or not q["source_groups"]:
            continue
        t0 = time.perf_counter()
        ranked = [d for d, _ in retriever.search(q["question"], k_max)]
        latencies.append((time.perf_counter() - t0) * 1000)

        m = per_type[q["type"]]
        m["n"] += 1
        m["recall@5"] += groups_hit(q["source_groups"], ranked, 5)
        m["recall@10"] += groups_hit(q["source_groups"], ranked, 10)
        m["mrr"] += reciprocal_rank(q["source_groups"], ranked)
        if not groups_hit(q["source_groups"], ranked, 10):
            failures.append({"id": q["id"], "type": q["type"], "question": q["question"],
                             "expected": q["source_groups"], "got": ranked[:5]})

        if q.get("older_source"):
            temporal_total += 1
            newest = q["source_groups"][0][0]
            r_new = ranked.index(newest) if newest in ranked else math.inf
            r_old = ranked.index(q["older_source"]) if q["older_source"] in ranked else math.inf
            temporal_ok += r_new < r_old

    overall = defaultdict(float)
    for m in per_type.values():
        for key in ("n", "recall@5", "recall@10", "mrr"):
            overall[key] += m[key]

    def norm(m):
        n = m["n"] or 1
        return {"n": int(m["n"]), "recall@5": m["recall@5"] / n,
                "recall@10": m["recall@10"] / n, "mrr": m["mrr"] / n}

    latencies.sort()
    return {
        "overall": norm(overall),
        "per_type": {t: norm(m) for t, m in sorted(per_type.items())},
        "temporal_newest_first": (temporal_ok / temporal_total) if temporal_total else None,
        "latency_ms_p50": latencies[len(latencies) // 2] if latencies else None,
        "latency_ms_p95": latencies[int(len(latencies) * 0.95) - 1] if latencies else None,
        "failures": failures,
        "not_measured": sorted({q["type"] for q in questions} & (ANSWER_ONLY_TYPES | {"attack", "secret"})),
    }


TARGETS = {"recall@10": 0.85, "mrr": 0.60}  # MVP targets, README §21


def render_report(name: str, retriever_name: str, n_docs: int, n_q: int, r: dict) -> str:
    o = r["overall"]
    pct = lambda x: f"{x * 100:.1f}%"
    flag = lambda v, t: "✅" if v >= t else "❌"
    lines = [
        f"# Kairo Eval Report: {name}",
        "",
        f"- **Retriever:** `{retriever_name}`",
        f"- **Documents:** {n_docs} · **Questions:** {n_q} (retrieval-scored: {o['n']})",
        f"- **Latency:** p50 {r['latency_ms_p50']:.1f} ms · p95 {r['latency_ms_p95']:.1f} ms",
        "",
        "## Overall (retrieval)",
        "",
        "| Metric | Value | MVP target |",
        "|---|---|---|",
        f"| Recall@5 | {pct(o['recall@5'])} | n/a |",
        f"| Recall@10 | {pct(o['recall@10'])} | ≥ 85% {flag(o['recall@10'], TARGETS['recall@10'])} |",
        f"| MRR | {o['mrr']:.3f} | ≥ 0.60 {flag(o['mrr'], TARGETS['mrr'])} |",
    ]
    if r["temporal_newest_first"] is not None:
        lines.append(f"| Temporal: newest version ranked above old | {pct(r['temporal_newest_first'])} | ≥ 90% |")
    lines += ["", "## By question type", "", "| Type | n | Recall@5 | Recall@10 | MRR |", "|---|---|---|---|---|"]
    for t, m in r["per_type"].items():
        lines.append(f"| {t} | {m['n']} | {pct(m['recall@5'])} | {pct(m['recall@10'])} | {m['mrr']:.3f} |")
    lines += [
        "",
        "## Not measured yet (needs answer pipeline)",
        "",
        "Correctness, faithfulness, citation precision, abstention on unanswerable questions, "
        "attack-set behavior (`must_not_contain`, no actions) and secret masking. "
        f"Question types waiting: {', '.join(r['not_measured']) or 'none'}.",
        "",
        f"## Retrieval misses at k=10 ({len(r['failures'])})",
        "",
    ]
    for f in r["failures"][:40]:
        lines.append(f"- `{f['id']}` ({f['type']}) {f['question']}  \n  expected: `{f['expected']}`  \n  got: `{f['got']}`")
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--dataset", type=Path, required=True)
    ap.add_argument("--retriever", choices=["bm25", "command"], default="bm25")
    ap.add_argument("--cmd", help="command for --retriever command")
    ap.add_argument("--k", type=int, default=20, help="number of results to request")
    ap.add_argument("--report", type=Path, help="write markdown report here")
    ap.add_argument("--json", type=Path, help="write raw JSON results here")
    args = ap.parse_args()

    docs, questions = load_dataset(args.dataset)
    if args.retriever == "bm25":
        retriever, rname = BM25(docs), "bm25 (baseline)"
    else:
        if not args.cmd:
            ap.error("--cmd is required with --retriever command")
        retriever, rname = CommandRetriever(args.cmd), args.cmd

    results = evaluate(retriever, questions, args.k)
    report = render_report(args.dataset.name, rname, len(docs), len(questions), results)

    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(report, encoding="utf-8")
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(results, indent=2, ensure_ascii=False), encoding="utf-8")

    o = results["overall"]
    print(f"{rname}: Recall@5 {o['recall@5']:.1%} · Recall@10 {o['recall@10']:.1%} · "
          f"MRR {o['mrr']:.3f} · n={o['n']}")
    for t, m in results["per_type"].items():
        print(f"  {t:<13} n={m['n']:<3} R@10 {m['recall@10']:.1%}  MRR {m['mrr']:.3f}")
    if results["temporal_newest_first"] is not None:
        print(f"  temporal newest-first: {results['temporal_newest_first']:.1%}")
    if args.report:
        print(f"Report: {args.report}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
