#!/usr/bin/env python3
"""Render the Kairo mark (docs/brand/kairo-mark.svg) to the app and website icons.

    python scripts/make_icons.py

Pillow only (no SVG renderer needed): the polygons below are the SVG's 64-unit geometry,
drawn supersampled, then downscaled. Run scripts/check_mark.py after changing them. Writes:
  apps/desktop/src-tauri/icons/{32x32,128x128,128x128@2x,icon}.png + icon.ico
  apps/web/assets/{favicon-32,apple-touch-icon,icon-512}.png
"""
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]

INK = (0x11, 0x11, 0x13)
AMBER = (0xF2, 0xB3, 0x3D)
PAPER = (0xF7, 0xF4, 0xEC)
FOLD = (0xBD, 0xB4, 0xA0)
# Folio K (ADR-0027).
STEM = [(12, 8), (24, 8), (24, 56), (18, 48), (12, 56)]  # the bookmark
UPPER = [(28, 32), (40, 8), (54, 8), (42, 32)]  # the turned page
LOWER = [(28, 32), (42, 32), (54, 56), (40, 56)]  # its shaded underside

PNGS = {
    "apps/desktop/src-tauri/icons/32x32.png": 32,
    "apps/desktop/src-tauri/icons/128x128.png": 128,
    "apps/desktop/src-tauri/icons/128x128@2x.png": 256,
    "apps/desktop/src-tauri/icons/icon.png": 512,
    "apps/web/assets/favicon-32.png": 32,
    "apps/web/assets/apple-touch-icon.png": 180,
    "apps/web/assets/icon-512.png": 512,
}
ICO = "apps/desktop/src-tauri/icons/icon.ico"
ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)


def render(size: int) -> Image.Image:
    k = max(4, 2048 // size)  # supersampling: one output pixel is k x k drawn pixels
    n = size * k
    u = n / 64
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    box = (0, 0, n - 1, n - 1)
    d.rounded_rectangle(box, radius=14 * u, fill=INK)
    # A one-pixel, 12 % white edge, so the ink tile doesn't vanish on a dark taskbar.
    edge = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    ImageDraw.Draw(edge).rounded_rectangle(box, radius=14 * u, outline=(255, 255, 255, 31), width=k)
    img.alpha_composite(edge)
    for polygon, colour in ((STEM, AMBER), (UPPER, PAPER), (LOWER, FOLD)):
        d.polygon([(x * u, y * u) for x, y in polygon], fill=colour)
    # BOX averages the supersampled pixels: no ringing (LANCZOS tinted small tiles blue).
    return img.resize((size, size), Image.BOX)


def main() -> None:
    for name, size in PNGS.items():
        path = ROOT / name
        path.parent.mkdir(parents=True, exist_ok=True)
        render(size).save(path)
    # Every .ico frame is rendered by us; otherwise Pillow shrinks the 256 px one with LANCZOS.
    frames = [render(s) for s in ICO_SIZES]
    frames[-1].save(ROOT / ICO, sizes=[(s, s) for s in ICO_SIZES], append_images=frames[:-1])
    print("icons written")


if __name__ == "__main__":
    main()
