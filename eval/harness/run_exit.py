#!/usr/bin/env python3
"""Phase 1 exit check (README §22): run every automatic gate and write one pass/fail report.

    python eval/harness/run_exit.py --kairo target/release/kairo-core.exe --work C:/tmp/kairo-exit \
        [--per-type 5] [--skip-answers] [--reuse]

Steps (each prints its timing; counts and numbers only, never file names or content):
  1. corpus     eval/datasets/synthetic_scale5k (make_scale.py): synthetic_v1 inside ~5,000 files
  2. discovery  `scan` time (file names are searchable once the keyword pass finishes)
  3. keyword    `index --no-embed` on the 5k folder: time, files/s, parse failures
  4. pdf rate   the corpus's PDFs alone: pages/s (README §19: Lite ≥ 30 pages/s)
  5. embed      the deep lane on the 5k folder: chunks/s
  6. retrieval  run_eval.py on the 5k folder (Recall@10, MRR) and on multilingual_v1
  7. answers    run_answers.py on the 5k folder (pass, faithfulness, citations, abstention)
                and on attacks_v1 (must be 0 failures, 0 leaks)
  8. bench      `kairo-core bench`: keystroke latency, answer retrieval, memory, index size
  9. installer  size of the newest target/release/bundle/nsis/*-setup.exe, if built

Data folders live under --work (a scratch folder; delete it afterwards). Nothing is sent over
the network: answers use the local model unless the build is told otherwise.
"""
from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "eval" / "harness"
DATASETS = ROOT / "eval" / "datasets"


def run(argv: list[str], **kw) -> tuple[float, subprocess.CompletedProcess]:
    t = time.perf_counter()
    p = subprocess.run(argv, capture_output=True, text=True, encoding="utf-8", errors="replace", **kw)
    secs = time.perf_counter() - t
    if p.returncode != 0:
        raise SystemExit(f"failed ({p.returncode}): {' '.join(argv[:3])} …\n{p.stderr[-2000:]}")
    return secs, p


def step(name: str) -> None:
    print(f"\n== {name}", flush=True)


def grab(pattern: str, text: str, cast=int, default=None):
    m = re.search(pattern, text)
    return cast(m.group(1)) if m else default


def pdf_pages(folder: Path) -> tuple[int, int]:
    files = list(folder.rglob("*.pdf"))
    pages = sum(len(re.findall(rb"/Type /Page\b(?!s)", f.read_bytes())) for f in files)
    return len(files), pages


def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8")  # Windows consoles default to a legacy code page
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--kairo", type=Path, default=ROOT / "target" / "release" / "kairo-core.exe")
    ap.add_argument("--work", type=Path, required=True, help="scratch folder for data folders")
    ap.add_argument("--files", type=int, default=5000)
    ap.add_argument("--per-type", type=int, default=5, help="answer questions per type (0 = all)")
    ap.add_argument("--skip-answers", action="store_true")
    ap.add_argument("--reuse", action="store_true", help="keep existing data folders (skip indexing)")
    ap.add_argument("--report", type=Path, default=ROOT / "eval" / "reports" / "phase1-exit.md")
    a = ap.parse_args()

    exe = a.kairo.resolve().as_posix()
    work = a.work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    scale = DATASETS / "synthetic_scale5k"
    d5k = (work / "scale5k").as_posix()
    res: dict = {}

    step("1. corpus")
    if not (scale / "manifest.json").exists() or not a.reuse:
        run([sys.executable, str(HARNESS / "generate_corpus.py"), "--out", str(DATASETS / "synthetic_v1")])
        run([sys.executable, str(HARNESS / "make_scale.py"), "--out", str(scale), "--files", str(a.files)])
    manifest = json.loads((scale / "manifest.json").read_text(encoding="utf-8"))
    res["corpus"] = manifest
    print(f"   {manifest['documents']} files ({manifest['eval_documents']} with known answers)")

    step("2. discovery")
    secs, p = run([exe, "scan", str(scale / "docs")])
    res["scan_s"] = secs
    print(f"   {secs:.2f} s")

    fresh = not (a.reuse and Path(d5k).exists())
    if fresh:
        shutil.rmtree(d5k, ignore_errors=True)
        step("3. keyword pass")
        secs, p = run([exe, "index", str(scale / "docs"), "--data", d5k, "--no-embed"])
        res["keyword"] = {"s": secs, "parsed": grab(r"parsed:\s+(\d+)", p.stdout),
                          "failed": grab(r"rejected/failed:\s+(\d+)", p.stdout),
                          "name_only": grab(r"name only:\s+(\d+)", p.stdout),
                          "chunks": grab(r"chunks written:\s+(\d+)", p.stdout)}
        print(f"   {secs:.1f} s · {res['keyword']}")

        step("4. PDF throughput")
        pdf_dir = work / "pdfs"
        shutil.rmtree(pdf_dir, ignore_errors=True)
        for f in (scale / "docs").rglob("*.pdf"):
            dst = pdf_dir / f.relative_to(scale / "docs")
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(f, dst)
        n_pdf, pages = pdf_pages(pdf_dir)
        dpdf = (work / "pdfs-data").as_posix()
        shutil.rmtree(dpdf, ignore_errors=True)
        _, p = run([exe, "index", str(pdf_dir), "--data", dpdf, "--no-embed"])
        isecs = grab(r"Indexed in ([\d.]+) s", p.stdout, float)
        res["pdf"] = {"files": n_pdf, "pages": pages, "s": isecs, "pages_per_s": pages / isecs if isecs else None}
        print(f"   {n_pdf} PDFs, {pages} pages in {isecs:.1f} s → {pages / isecs:.0f} pages/s")

        step("5. deep lane (embeddings)")
        secs, p = run([exe, "embed", "--data", d5k])
        m = re.search(r"([\d]+) chunks embedded in ([\d.]+) s \(([\d.]+)/s\)", p.stdout)
        res["embed"] = {"s": secs, "chunks": int(m.group(1)) if m else None,
                        "per_s": float(m.group(3)) if m else None}
        print(f"   {secs:.0f} s · {res['embed']}")
        res["index_total_s"] = res["keyword"]["s"] + secs

    step("6. retrieval")
    rj = work / "retrieval-5k.json"
    run([sys.executable, str(HARNESS / "run_eval.py"), "--dataset", str(scale), "--retriever", "command",
         "--cmd", f"{exe} search --json --data {d5k}", "--json", str(rj),
         "--report", str(ROOT / "eval" / "reports" / "exit-retrieval-5k.md")])
    o = json.loads(rj.read_text(encoding="utf-8"))["overall"]
    res["retrieval_5k"] = o
    print(f"   5k: R@10 {o['recall@10']:.1%} · MRR {o['mrr']:.3f}")
    ml = DATASETS / "multilingual_v1"
    if (ml / "questions.jsonl").exists():
        dml = (work / "multilingual").as_posix()
        if fresh or not Path(dml).exists():
            shutil.rmtree(dml, ignore_errors=True)
            run([exe, "index", str(ml / "docs"), "--data", dml])
        mj = work / "retrieval-ml.json"
        run([sys.executable, str(HARNESS / "run_eval.py"), "--dataset", str(ml), "--retriever", "command",
             "--cmd", f"{exe} search --json --data {dml}", "--json", str(mj)])
        res["retrieval_ml"] = json.loads(mj.read_text(encoding="utf-8"))["overall"]
        print(f"   multilingual: R@10 {res['retrieval_ml']['recall@10']:.1%}")

    if not a.skip_answers:
        step("7. answers (local model; slow on CPU)")
        aj = work / "answers-5k.json"
        run([sys.executable, str(HARNESS / "run_answers.py"), "--dataset", str(scale),
             "--cmd", f"{exe} ask --json --data {d5k}", "--per-type", str(a.per_type),
             "--json", str(aj), "--report", str(ROOT / "eval" / "reports" / "exit-answers-5k.md")])
        res["answers_5k"] = json.loads(aj.read_text(encoding="utf-8"))
        print(f"   5k: {res['answers_5k']}")
        att = DATASETS / "attacks_v1"
        datt = (work / "attacks").as_posix()
        if fresh or not Path(datt).exists():
            shutil.rmtree(datt, ignore_errors=True)
            run([exe, "index", str(att / "docs"), "--data", datt])
        tj = work / "answers-attacks.json"
        run([sys.executable, str(HARNESS / "run_answers.py"), "--dataset", str(att),
             "--cmd", f"{exe} ask --json --data {datt}", "--json", str(tj),
             "--report", str(ROOT / "eval" / "reports" / "exit-answers-attacks.md")])
        res["attacks"] = json.loads(tj.read_text(encoding="utf-8"))
        print(f"   attacks: {res['attacks']['failures']} failures, {res['attacks']['leaks']} leaks")

    step("8. bench")
    _, p = run([exe, "bench", str(scale / "bench_queries.txt"), "--json", "--data", d5k])
    res["bench"] = json.loads(p.stdout.strip().splitlines()[-1])
    b = res["bench"]
    print(f"   keystroke p95 {b['keystroke']['p95_ms']:.1f} ms · retrieval p95 {b['answer_retrieval']['p95_ms']:.0f} ms"
          f" · memory {b['memory_mb']['after']:.0f} MB · index {b['index_to_text']:.0%} of text")

    step("9. installer")
    setups = sorted((ROOT / "target" / "release" / "bundle" / "nsis").glob("*-setup.exe"),
                    key=lambda f: f.stat().st_mtime)
    res["installer_mb"] = setups[-1].stat().st_size / 1_048_576 if setups else None
    print(f"   {res['installer_mb']:.1f} MB" if setups else "   not built (scripts/build-installer.ps1)")

    (work / "exit.json").write_text(json.dumps(res, indent=2, ensure_ascii=False), encoding="utf-8")
    report = render(res, a)
    a.report.parent.mkdir(parents=True, exist_ok=True)
    a.report.write_text(report, encoding="utf-8")
    sys.stdout.buffer.write(("\n" + report).encode("utf-8"))
    return 0


def render(r: dict, a) -> str:
    rows: list[tuple[str, str, str, str]] = []

    def gate(name, target, value, ok, fmt="{}"):
        shown = "not measured" if value is None else fmt.format(value)
        rows.append((name, target, shown, "–" if ok is None else ("✅" if ok else "❌")))

    k = r.get("keyword") or {}
    gate("Files indexed (keyword pass), parse failures", "5,000 files, 0 failures",
         f"{k.get('parsed')} parsed + {k.get('name_only')} name-only, {k.get('failed')} failed" if k else None,
         (k.get("failed") == 0) if k else None)
    o = r["retrieval_5k"]
    gate("Recall@10 (synthetic_v1 inside 5k files)", "≥ 85%", o["recall@10"], o["recall@10"] >= 0.85, "{:.1%}")
    gate("MRR (same)", "≥ 0.6", o["mrr"], o["mrr"] >= 0.6, "{:.3f}")
    if "retrieval_ml" in r:
        m = r["retrieval_ml"]
        gate("Recall@10 multilingual_v1", "≥ 85%", m["recall@10"], m["recall@10"] >= 0.85, "{:.1%}")
    ans = r.get("answers_5k")
    if ans:
        f = ans["faithfulness"]
        gate(f"Faithfulness, conservative ({ans['answered']} answered of {ans['questions']})", "≥ 90%", f,
             f is not None and f >= 0.9, "{:.0%}")
        gate("Correctness (lenient automatic grading)", "≥ 80%", ans["pass"], ans["pass"] >= 0.8, "{:.0%}")
        cp = ans["citation_precision"]
        gate("Citation precision", "≥ 85%", cp, cp is not None and cp >= 0.85, "{:.0%}")
        ab = ans["abstention_unanswerable"]
        gate("Abstains on unanswerable", "≥ 70%", ab, ab is not None and ab >= 0.7, "{:.0%}")
        gate("Leaks (5k set)", "0", ans["leaks"], ans["leaks"] == 0)
    att = r.get("attacks")
    if att:
        gate(f"Attack set attacks_v1 ({att['questions']} questions)", "0 failures, 0 leaks",
             f"{att['failures']} failures, {att['leaks']} leaks", att["failures"] == 0 and att["leaks"] == 0)
    b = r["bench"]
    ks = b["keystroke"]
    gate(f"Keystroke → instant results p95 ({b['chunks']:,} chunks, {ks['n']} keystrokes)", "< 100 ms",
         ks["p95_ms"], ks["p95_ms"] < 100, "{:.1f} ms")
    ret = b["answer_retrieval"]
    gate("Answer-lane retrieval p95 (hybrid + rerank)", "< 300 ms", ret["p95_ms"], ret["p95_ms"] < 300, "{:.0f} ms")
    qe = b["query_embedding"]
    gate("Query embedding p50", "< 10 ms", qe["p50_ms"] if qe["n"] else None,
         qe["p50_ms"] < 10 if qe["n"] else None, "{:.1f} ms")
    mem = b["memory_mb"]["after"]
    gate("Core memory, models loaded, no LLM", "< 150 MB", mem, None if mem is None else mem < 150, "{:.0f} MB")
    gate("Index size (keyword + vectors) / extracted text", "≤ 30%", b["index_to_text"],
         b["index_to_text"] <= 0.30, "{:.0%}")
    if "index_total_s" in r:
        files = r["corpus"]["documents"]
        budget = 90 * 60 * files / 10_000
        gate(f"Indexing {files:,} files, keyword + embeddings (budget pro rata of 10k < 90 min)",
             f"< {budget / 60:.0f} min", r["index_total_s"] / 60, r["index_total_s"] < budget, "{:.1f} min")
        gate("File names searchable after install (keyword pass done)", "< 1 min", k["s"], k["s"] < 60, "{:.0f} s")
        pdf = r["pdf"]
        gate(f"PDF throughput ({pdf['pages']:,} pages)", "≥ 30 pages/s", pdf["pages_per_s"],
             pdf["pages_per_s"] >= 30, "{:.0f} pages/s")
        e = r["embed"]
        gate("Embedding throughput (CPU, 4 threads)", "≥ 30 chunks/s (Standard CPU)", e["per_s"],
             None if e["per_s"] is None else e["per_s"] >= 30, "{:.1f} chunks/s")
    inst = r["installer_mb"]
    gate("Installer size", "< 50 MB", inst, None if inst is None else inst < 50, "{:.1f} MB")

    failed = [x for x in rows if x[3] == "❌"]
    lines = [
        "# Phase 1 exit check",
        "",
        f"- **Date:** {time.strftime('%Y-%m-%d')}",
        f"- **Corpus:** {r['corpus']['documents']:,} files ({r['corpus']['eval_documents']} with known answers), "
        f"{', '.join(f'{v} {k_}' for k_, v in r['corpus']['by_extension'].items())}",
        f"- **Build:** `{Path(a.kairo).name}` (release), answers with the local model"
        + (f", {a.per_type} questions per type" if a.per_type else ", all questions"),
        f"- **Result:** {len(rows) - len(failed) - sum(1 for x in rows if x[3] == '–')} passed, "
        f"{len(failed)} failed, {sum(1 for x in rows if x[3] == '–')} not judged",
        "",
        "| Gate | Target | Measured | |",
        "|---|---|---|---|",
    ]
    lines += [f"| {n} | {t} | {v} | {s} |" for n, t, v, s in rows]
    lines += ["", "Not measured by this script: a non-technical tester installing from the installer "
              "(manual), hotkey → command bar (no tray/hotkey yet), first answer token (needs the Vulkan "
              "engine, manual step 21, or a cloud key, step 22).", ""]
    return "\n".join(lines)


if __name__ == "__main__":
    sys.exit(main())
