#!/usr/bin/env python3
"""Render the Kairo mark (docs/brand/kairo-mark.svg) to the app and website icons.

    python scripts/make_icons.py

Pillow only (no SVG renderer needed): the geometry below mirrors the SVG's 64-unit grid and
is drawn 16x supersampled, then downscaled. Writes:
  apps/desktop/src-tauri/icons/{32x32,128x128,128x128@2x,icon}.png + icon.ico
  apps/web/assets/{favicon-32,apple-touch-icon,icon-512}.png
"""
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[1]
S = 16  # supersampling: 64 units -> 1024 px

TILE = ((0x1D, 0x21, 0x32), (0x07, 0x08, 0x0C))
SPARK = ((0x9A, 0xA8, 0xFF), (0xC3, 0x8B, 0xFF))
STROKE = (0xF4, 0xF5, 0xF8)
W = 5.6
LINES = [((22, 16.5), (22, 47.5)), ((23, 34), (35, 23)), ((29.2, 28.4), (42, 47.5))]
DOT = (43, 16.5, 4.3)


def gradient(size: int, a, b) -> Image.Image:
    """Diagonal (top-left -> bottom-right) linear gradient."""
    v = Image.linear_gradient("L").resize((size, size))  # top -> bottom
    h = v.transpose(Image.Transpose.ROTATE_90).transpose(Image.Transpose.FLIP_LEFT_RIGHT)  # left -> right
    g = ImageChops.add(v, h, scale=2)  # (x + y) / 2: a true diagonal ramp
    return Image.composite(Image.new("RGB", (size, size), b), Image.new("RGB", (size, size), a), g)


def u(v: float) -> float:
    return v * S


def render() -> Image.Image:
    n = 64 * S
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    mask = Image.new("L", (n, n), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, n - 1, n - 1), radius=u(15), fill=255)
    tile = gradient(n, *TILE).convert("RGBA")
    img.paste(tile, (0, 0), mask)

    # Hairline inner border.
    border = Image.new("L", (n, n), 0)
    d = ImageDraw.Draw(border)
    d.rounded_rectangle((u(.5), u(.5), n - u(.5), n - u(.5)), radius=u(14.5), outline=23, width=S)
    img = Image.alpha_composite(img, Image.merge("RGBA", (border.point(lambda _: 255),) * 3 + (border,)))

    # Halo behind the spark.
    cx, cy, r = DOT
    halo = Image.new("L", (n, n), 0)
    ImageDraw.Draw(halo).ellipse((u(cx - 6), u(cy - 6), u(cx + 6), u(cy + 6)), fill=120)
    halo = halo.filter(ImageFilter.GaussianBlur(u(3)))
    halo = ImageChops.multiply(halo, mask)
    img = Image.alpha_composite(img, Image.merge("RGBA", (
        Image.new("L", (n, n), 0xA9), Image.new("L", (n, n), 0x9B), Image.new("L", (n, n), 0xFF), halo)))

    # The K: round-capped strokes.
    k = Image.new("L", (n, n), 0)
    d = ImageDraw.Draw(k)
    half = u(W) / 2
    for (x1, y1), (x2, y2) in LINES:
        d.line((u(x1), u(y1), u(x2), u(y2)), fill=255, width=round(u(W)))
        for x, y in ((x1, y1), (x2, y2)):
            d.ellipse((u(x) - half, u(y) - half, u(x) + half, u(y) + half), fill=255)
    img = Image.alpha_composite(img, Image.merge("RGBA", tuple(Image.new("L", (n, n), c) for c in STROKE) + (k,)))

    # The spark.
    dot = Image.new("L", (n, n), 0)
    ImageDraw.Draw(dot).ellipse((u(cx - r), u(cy - r), u(cx + r), u(cy + r)), fill=255)
    spark = gradient(n, *SPARK).convert("RGBA")
    spark.putalpha(dot)
    return Image.alpha_composite(img, spark)


def main() -> None:
    big = render()
    out = lambda s: big.resize((s, s), Image.LANCZOS)  # noqa: E731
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
