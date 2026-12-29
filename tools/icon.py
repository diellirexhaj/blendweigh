"""Draws the sign of the program into crates/app/assets, as a picture and as an icon for Windows,
and into docs as a drawing.

    python tools/icon.py
"""
from pathlib import Path

from PIL import Image, ImageDraw

HOME = Path(__file__).resolve().parent.parent
OUT = HOME / "crates/app/assets"
# A map of three tiles, 16 units wide, the same as in crates/ui/src/icons.rs: x, y, width, height, colour
TILES = [(0, 0, 9.6, 16, "#8fd8ea"), (10.8, 0, 5.2, 9.2, "#e4e4e4"), (10.8, 10.4, 5.2, 5.6, "#828282")]


def sign(n):
    s = max(1, 2048 // n)
    big = n * s
    im = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, big - 1, big - 1), big * 0.18, fill="#1d1d1d")
    # Small pictures need less air around them.
    air = 0.12 if n <= 24 else 0.2
    k = big * (1 - 2 * air) / 16
    for x, y, w, h, c in TILES:
        d.rectangle((big * air + x * k, big * air + y * k, big * air + (x + w) * k - 1, big * air + (y + h) * k - 1), fill=c)
    return im.resize((n, n), Image.LANCZOS)


OUT.mkdir(exist_ok=True)
sign(256).save(OUT / "icon.png", optimize=True)
sizes = [16, 20, 24, 32, 48, 64, 256]
all = [sign(n) for n in sizes]
all[-1].save(OUT / "blendweigh.ico", sizes=[(n, n) for n in sizes], append_images=all[:-1])
tiles = "".join(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{c}"/>' for x, y, w, h, c in TILES)
(HOME / "docs/icon.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256"><rect width="256" height="256" rx="46" fill="#1d1d1d"/>'
    f'<g transform="translate(51.2 51.2) scale(9.6)">{tiles}</g></svg>\n',
    encoding="utf-8",
)
