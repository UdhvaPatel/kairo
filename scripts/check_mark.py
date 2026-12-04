#!/usr/bin/env python3
"""Fail if any hand-written copy of the Kairo mark differs from Folio K (ADR-0027).

    python scripts/check_mark.py            # this repository
    python scripts/check_mark.py <folder>   # another copy of it (to test the check itself)
"""
import re
import sys
from pathlib import Path

ROOT = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parents[1]).resolve()
sys.path.insert(0, str(ROOT / "scripts"))
sys.dont_write_bytecode = True
import make_icons  # noqa: E402
from PIL import Image  # noqa: E402

STEM = ((12, 8), (24, 8), (24, 56), (18, 48), (12, 56))
UPPER = ((28, 32), (40, 8), (54, 8), (42, 32))
LOWER = ((28, 32), (42, 32), (54, 56), (40, 56))

# How many copies of (stem, upper, lower) each file holds.
COPIES = {
    "docs/brand/kairo-mark.svg": (1, 1, 1),
    "docs/brand/kairo-mark-flat.svg": (1, 1, 1),
    "apps/web/assets/kairo-mark.svg": (1, 1, 1),
    "apps/desktop/ui/index.html": (3, 4, 4),  # tile, flat, sidebar; the intro draws its stem in CSS
    "apps/desktop/ui/app.js": (1, 0, 0),  # the thinking orb's bookmark
    "apps/web/index.html": (5, 6, 6),  # tile, flat, header, footer, closing logo, intro pages
    "apps/web/main.js": (1, 0, 0),  # the thinking orb's bookmark
}
# Numbers worked out from the geometry, which the polygon check cannot see.
DERIVED = {
    "apps/desktop/ui/index.html": ['viewBox="12 8 42 48"'],
    "apps/web/index.html": ['viewBox="12 8 42 48"'],
    "apps/desktop/ui/style.css": ["left: 21px; top: 14px; width: 21px; height: 84px", "50% 83.333%"],
    "apps/web/styles.css": ["left: 21px; top: 14px; width: 21px; height: 84px", "50% 83.333%"],
    "apps/desktop/ui/motion.js": ["42 * unit", "12 * unit", "8 * unit"],
}
# What is left over from the mark before Folio K.
OLD = ["M13 11H25", "L40.5 32", "L19 47.5", "(19, 47.5)", "(40.5, 32)", "86.9%", "22.75px",
       "19.25px", "73.5px", "10 8 46 48", "46 * unit"]


def polygon(path_data):
    points, x, y = [], 0.0, 0.0
    for command, args in re.findall(r"([MLHV])([^MLHVZ]*)", path_data):
        numbers = [float(v) for v in args.split()]
        if command == "H":
            pairs = [(v, y) for v in numbers]
        elif command == "V":
            pairs = [(x, v) for v in numbers]
        else:
            pairs = list(zip(numbers[::2], numbers[1::2]))
        for x, y in pairs:
            points.append((x, y))
    return tuple(points)


def main() -> int:
    problems = []
    for name, wanted in COPIES.items():
        text = (ROOT / name).read_text(encoding="utf-8")
        shapes = [polygon(d) for d in re.findall(r'"(M[\d .MLHV]+Z)"', text)]
        found = tuple(shapes.count(s) for s in (STEM, UPPER, LOWER))
        if found != wanted:
            problems.append(f"{name}: (stem, upper, lower) copies are {found}, expected {wanted}")
    for name, needles in DERIVED.items():
        text = (ROOT / name).read_text(encoding="utf-8")
        problems += [f"{name}: missing {n!r}" for n in needles if n not in text]
    sources = [p for folder in ("apps", "scripts", "docs/brand") for p in (ROOT / folder).rglob("*")
               if p.suffix in {".html", ".css", ".js", ".py", ".svg"} and p.name != "check_mark.py"
               and not {"target", "node_modules", "gen"} & set(p.parts)]
    for path in sources:
        text = path.read_text(encoding="utf-8", errors="replace")
        problems += [f"{path.relative_to(ROOT).as_posix()}: old mark value {o!r}" for o in OLD if o in text]
    for label, shape, source in (("STEM", STEM, make_icons.STEM), ("UPPER", UPPER, make_icons.UPPER),
                                 ("LOWER", LOWER, make_icons.LOWER)):
        if tuple(source) != shape:
            problems.append(f"scripts/make_icons.py: {label} differs")
    for name, size in make_icons.PNGS.items():
        if Image.open(ROOT / name).convert("RGBA").tobytes() != make_icons.render(size).tobytes():
            problems.append(f"{name}: out of date, run scripts/make_icons.py")
    for line in problems:
        print(line)
    print("mark: FAILED" if problems else "mark: every copy matches")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
