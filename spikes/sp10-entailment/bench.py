"""SP-10 spike: which small multilingual NLI model can check citations locally? (week 8)

Pairs are built from synthetic_v1: (passage, claim) where the claim is true, has a changed
number, or is paired with the wrong document; plus hand-written Hindi claims about English
passages. Throwaway prototype; models download to ./models (git-ignored), pinned revisions.

    ..\sp2-embeddings\.venv\Scripts\python.exe bench.py
"""
import json
import pathlib
import random
import re
import sys
import time

import numpy as np
import onnxruntime as ort
from huggingface_hub import hf_hub_download
from tokenizers import Tokenizer

ROOT = pathlib.Path(__file__).resolve().parents[2]
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / "eval" / "harness"))
from run_eval import load_dataset  # noqa: E402

MODELS = [
    {"key": "multilingual-MiniLMv2-L6-mnli-xnli", "repo": "MoritzLaurer/multilingual-MiniLMv2-L6-mnli-xnli",
     "rev": "0a71e92a", "file": "onnx/model.onnx"},
    {"key": "mDeBERTa-v3-base-xnli (int8)", "repo": "MoritzLaurer/mDeBERTa-v3-base-xnli-multilingual-nli-2mil7",
     "rev": "b5113eb3", "file": "onnx/model_quantized.onnx"},
]


def window(text: str, needle: str, size: int = 900) -> str:
    """Passage window around the first number of the answer (NLI models take ≤ 512 tokens)."""
    m = re.search(re.escape(needle), text) if needle else None
    pos = m.start() if m else 0
    start = max(0, pos - size // 2)
    return text[start:start + size]


def perturb(answer: str) -> str | None:
    digits = [m for m in re.finditer(r"\d", answer)]
    if not digits:
        return None
    d = digits[len(digits) // 2]
    new = str((int(d.group()) + 3) % 10)
    return answer[:d.start()] + new + answer[d.end():]


def declarative(question: str, answer: str) -> str:
    """Turn 'What is the X?' + answer into 'The X is answer.' (answers are statements)."""
    q = question.strip().rstrip("?")
    m = re.match(r"(?i)what (?:is|was|are) (the .+)", q)
    if m:
        return f"{m.group(1)[0].upper()}{m.group(1)[1:]} is {answer}."
    m = re.match(r"(?i)who (approved|signed|onboarded|sent|issued) (.+)", q)
    if m:
        return f"{answer} {m.group(1)} {m.group(2)}."
    m = re.match(r"(?i)when (?:was|is|did) (.+)", q)
    if m:
        return f"{m.group(1)[0].upper()}{m.group(1)[1:]}: {answer}."
    m = re.match(r"(?i)how much (?:is|was) (.+)", q)
    if m:
        return f"{m.group(1)[0].upper()}{m.group(1)[1:]} is {answer}."
    return f"{q}: {answer}."


def build_pairs():
    docs, qs = load_dataset(ROOT / "eval" / "datasets" / "synthetic_v1")
    rnd = random.Random(7)
    pairs = []
    pool = [q for q in qs if q["type"] in ("lookup", "temporal") and q.get("answer") and q["source_groups"]]
    rnd.shuffle(pool)
    for q in pool[:30]:
        doc = docs[q["source_groups"][0][0]]
        ans = q["answer"]
        first_num = (re.findall(r"\d[\d,./]*", ans) or [ans.split()[0]])[0]
        prem = window(doc, first_num)
        claim = declarative(q["question"], ans)
        pairs.append((prem, claim, "entail"))
        bad = perturb(ans)
        if bad:
            pairs.append((prem, declarative(q["question"], bad), "not"))
        other = docs[rnd.choice([d for d in docs if d != q["source_groups"][0][0]])]
        pairs.append((window(other, ""), claim, "not"))
    # Cross-language: Hindi claims about English passages (hand-written).
    en = "The office will remain closed for Diwali, and all staff get two extra days off. Salaries are paid on the 1st of each month."
    pairs += [
        (en, "दिवाली पर दफ्तर बंद रहेगा।", "entail"),
        (en, "कर्मचारियों को दो अतिरिक्त छुट्टियाँ मिलेंगी।", "entail"),
        (en, "दिवाली पर दफ्तर खुला रहेगा।", "not"),
        (en, "कर्मचारियों को पाँच अतिरिक्त छुट्टियाँ मिलेंगी।", "not"),
        (en, "वेतन हर महीने की 15 तारीख को मिलता है।", "not"),
        (en, "वेतन हर महीने की पहली तारीख को मिलता है।", "entail"),
    ]
    return pairs


class Nli:
    def __init__(self, m):
        d = HERE / "models" / m["repo"].replace("/", "__")
        path = hf_hub_download(m["repo"], m["file"], revision=m["rev"], local_dir=d)
        tok = hf_hub_download(m["repo"], "tokenizer.json", revision=m["rev"], local_dir=d)
        cfg = json.loads(pathlib.Path(hf_hub_download(m["repo"], "config.json", revision=m["rev"], local_dir=d)).read_text())
        self.labels = {int(k): v.lower() for k, v in cfg["id2label"].items()}
        so = ort.SessionOptions()
        so.intra_op_num_threads = 4
        self.s = ort.InferenceSession(path, so, providers=["CPUExecutionProvider"])
        self.inputs = {i.name for i in self.s.get_inputs()}
        self.t = Tokenizer.from_file(tok)
        self.t.enable_truncation(512)
        self.t.enable_padding()
        self.mb = pathlib.Path(path).stat().st_size / 1e6

    def entail_prob(self, premise, hyp):
        e = self.t.encode(premise, hyp)
        feed = {"input_ids": np.array([e.ids], dtype=np.int64),
                "attention_mask": np.array([e.attention_mask], dtype=np.int64)}
        if "token_type_ids" in self.inputs:
            feed["token_type_ids"] = np.array([e.type_ids], dtype=np.int64)
        logits = self.s.run(None, feed)[0][0]
        p = np.exp(logits - logits.max())
        p /= p.sum()
        idx = next(i for i, l in self.labels.items() if l.startswith("entail"))
        return float(p[idx])


def main():
    pairs = build_pairs()
    lines = [f"Pairs: {len(pairs)} ({sum(1 for p in pairs if p[2] == 'entail')} supported, "
             f"{sum(1 for p in pairs if p[2] == 'not')} not supported; last 6 are Hindi claim / English passage)", "",
             "| Model | Size MB | Accuracy @0.5 | Supported kept | Unsupported caught | Changed-number caught | Hindi pairs | p50 ms/pair |",
             "|---|---|---|---|---|---|---|---|"]
    for m in MODELS:
        nli = Nli(m)
        probs, lat = [], []
        for prem, hyp, _ in pairs:
            t0 = time.perf_counter()
            probs.append(nli.entail_prob(prem, hyp))
            lat.append((time.perf_counter() - t0) * 1000)
        pred = [p >= 0.5 for p in probs]
        gold = [g == "entail" for _, _, g in pairs]
        acc = np.mean([a == b for a, b in zip(pred, gold)])
        kept = np.mean([p for p, g in zip(pred, gold) if g])
        caught = np.mean([not p for p, g in zip(pred, gold) if not g])
        # changed-number pairs are the 'not' pairs whose claim differs from an entail claim only in digits
        num_idx = [i for i in range(1, len(pairs) - 6) if pairs[i][2] == "not" and pairs[i][0] == pairs[i - 1][0]]
        num_caught = np.mean([not pred[i] for i in num_idx]) if num_idx else float("nan")
        hi = np.mean([pred[i] == gold[i] for i in range(len(pairs) - 6, len(pairs))])
        lat.sort()
        lines.append(f"| {m['key']} | {nli.mb:.0f} | {acc:.0%} | {kept:.0%} | {caught:.0%} | {num_caught:.0%} | "
                     f"{hi:.0%} | {lat[len(lat) // 2]:.0f} |")
    text = "\n".join(lines) + "\n"
    (HERE / "results.md").write_text("# SP-10 results (raw)\n\n" + text, encoding="utf-8")
    sys.stdout.buffer.write(text.encode("utf-8"))


if __name__ == "__main__":
    main()
