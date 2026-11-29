#!/usr/bin/env python3
"""Render the Kairo mark (docs/brand/kairo-mark.svg) to the app and website icons.

    python scripts/make_icons.py

Pillow only (no SVG renderer needed): the polygons below are the SVG's 64-unit geometry,
drawn 16x supersampled, then downscaled. Writes:
  apps/desktop/src-tauri/icons/{32x32,128x128,128x128@2x,icon}.png + icon.ico
  apps/web/assets/{favicon-32,apple-touch-icon,icon-512}.png
"""
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
S = 16  # supersampling: 64 units -> 1024 px

INK = (0x11, 0x11, 0x13)
AMBER = (0xF2, 0xB3, 0x3D)
PAPER = (0xF7, 0xF4, 0xEC)
STEM = [(13, 11), (25, 11), (25, 53), (19, 47.5), (13, 53)]  # the bookmark
CHEVRON = [(28, 32), (40, 11), (52, 11), (40.5, 32), (52, 53), (40, 53)]  # the K's arms


def render() -> Image.Image:
    n = 64 * S
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, n - 1, n - 1), radius=14 * S, fill=INK)
    d.polygon([(x * S, y * S) for x, y in STEM], fill=AMBER)
    d.polygon([(x * S, y * S) for x, y in CHEVRON], fill=PAPER)
    return img


def main() -> None:
    big = render()

    def out(s: int) -> Image.Image:
        # BOX averages the supersampled pixels: no ringing (LANCZOS tinted small tiles blue).
        return big.resize((s, s), Image.BOX)

    icons = ROOT / "apps" / "desktop" / "src-tauri" / "icons"
    out(32).save(icons / "32x32.png")
    out(128).save(icons / "128x128.png")
    out(256).save(icons / "128x128@2x.png")
    out(512).save(icons / "icon.png")
    out(256).save(icons / "icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
    web = ROOT / "apps" / "web" / "assets"
    web.mkdir(parents=True, exist_ok=True)
    out(32).save(web / "favicon-32.png")
    out(180).save(web / "apple-touch-icon.png")
    out(512).save(web / "icon-512.png")
    print("icons written")


if __name__ == "__main__":
    main()
