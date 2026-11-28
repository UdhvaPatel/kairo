"""Download Kairo's pinned models into ./models and verify SHA-256 (config/models.json).

    python scripts/fetch_models.py                  # download from Hugging Face (pinned revision)
    python scripts/fetch_models.py --model gte-multilingual-reranker-base   # optional reranker (341 MB)
    python scripts/fetch_models.py --gpu            # also the fp32 files for GPU indexing (~470 MB)
    python scripts/fetch_models.py --from-dir DIR   # copy from a local folder instead (e.g. the SP-2 spike)

Only the standard library is used. Nothing is sent except the HTTPS file requests.
"""
import argparse
import hashlib
import json
import pathlib
import shutil
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent


def sha256(p: pathlib.Path) -> str:
    h = hashlib.sha256()
    with p.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--from-dir", type=pathlib.Path, help="copy files from DIR/<relative path>")
    ap.add_argument("--out", type=pathlib.Path, default=ROOT / "models")
    ap.add_argument("--model", default=None, help="only this model key")
    ap.add_argument("--gpu", action="store_true", help="also fetch fp32 files for GPU indexing")
    ap.add_argument("--all", action="store_true", help="include optional models (reranker)")
    args = ap.parse_args()
    manifest = json.loads((ROOT / "config" / "models.json").read_text(encoding="utf-8"))
    bad = 0
    for key, m in manifest.items():
        if key.startswith("_") or (args.model and key != args.model):
            continue
        if m.get("optional") and args.model != key and not args.all:
            print(f"skip    {key} (optional; --model {key} or --all)")
            continue
        files = dict(m["files"])
        if args.gpu:
            files.update(m.get("gpu_files", {}))
        for rel, want in files.items():
            if rel.startswith("_"):
                continue
            dest = args.out / key / rel
            if dest.exists() and sha256(dest) == want:
                print(f"ok      {key}/{rel}")
                continue
            dest.parent.mkdir(parents=True, exist_ok=True)
            tmp = dest.with_suffix(dest.suffix + ".part")
            if args.from_dir:
                shutil.copyfile(args.from_dir / rel, tmp)
            else:
                url = f"https://huggingface.co/{m['repo']}/resolve/{m['revision']}/{rel}"
                print(f"fetch   {url}")
                with urllib.request.urlopen(url) as r, tmp.open("wb") as f:
                    shutil.copyfileobj(r, f, 1 << 20)
            got = sha256(tmp)
            if got != want:
                tmp.unlink()
                print(f"BAD     {key}/{rel}: sha256 {got} != {want}", file=sys.stderr)
                bad += 1
                continue
            tmp.replace(dest)
            print(f"saved   {key}/{rel}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
