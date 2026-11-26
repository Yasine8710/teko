"""Builds the Teko wordmark and lock-ups (outlined Nunito ExtraBold, SIL OFL 1.1) into knowledge/brand.

Run: python scripts/brand.py   (downloads Nunito once into the temp folder; the SVGs hold outlines only)
The six Pebble mood SVGs come from: cargo run -p teko-pebble --example brand -- ../knowledge/brand
"""
import pathlib
import re
import tempfile
import urllib.request

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

OUT = pathlib.Path(__file__).parent.parent / "knowledge" / "brand"
URL = "https://github.com/google/fonts/raw/main/ofl/nunito/Nunito%5Bwght%5D.ttf"
WORD = "teko"
WEIGHT = 800
INK = "#1b2336"  # --text on Pearl
INK_NIGHT = "#eef0fa"  # --text on Pearl Night


def font():
    path = pathlib.Path(tempfile.gettempdir()) / "Nunito[wght].ttf"
    if not path.exists():
        urllib.request.urlretrieve(URL, path)
    return instancer.instantiateVariableFont(TTFont(path), {"wght": WEIGHT})


def outline(f):
    """One SVG path for WORD, y pointing down, left edge at x=0, plus its width and height."""
    gs = f.getGlyphSet()
    cmap = f.getBestCmap()
    x = 0
    parts = []
    box = [1e9, 1e9, -1e9, -1e9]
    for ch in WORD:
        name = cmap[ord(ch)]
        g = gs[name]
        bp = BoundsPen(gs)
        g.draw(bp)
        pen = SVGPathPen(gs, ntos=lambda v: f"{v:.1f}".rstrip("0").rstrip("."))
        g.draw(TransformPen(pen, (1, 0, 0, -1, x, 0)))
        parts.append(pen.getCommands())
        b = bp.bounds
        box = [min(box[0], x + b[0]), min(box[1], -b[3]), max(box[2], x + b[2]), max(box[3], -b[1])]
        x += g.width
    return " ".join(parts), box


def pebble_inner(mood="idle"):
    svg = (OUT / f"pebble-{mood}.svg").read_text(encoding="utf-8")
    return re.search(r"<svg[^>]*>(.*)</svg>", svg, re.S).group(1)


def wordmark(path, box, ink):
    x0, y0, x1, y1 = box
    pad = 8
    w, h = x1 - x0 + 2 * pad, y1 - y0 + 2 * pad
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.0f} {h:.0f}" width="{w / 4:.0f}" height="{h / 4:.0f}" role="img" aria-label="teko">'
        f'<path transform="translate({pad - x0:.1f} {pad - y0:.1f})" fill="{ink}" d="{path}"/></svg>\n'
    ), w, h


def lockup(path, box, ink):
    x0, y0, x1, y1 = box
    ww, wh = x1 - x0, y1 - y0
    size = 100  # the Pebble is 100 units tall
    scale = 64 / wh  # the wordmark's letter height is 64 units next to the 100 unit Pebble
    gap = 22
    width = size + gap + ww * scale
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.0f} {size}" width="{width * 2:.0f}" height="{size * 2}" role="img" aria-label="Teko">'
        f"<g>{pebble_inner()}</g>"
        f'<path transform="translate({size + gap} {(size - wh * scale) / 2 + 2:.1f}) scale({scale:.4f}) translate({-x0:.1f} {-y0:.1f})" fill="{ink}" d="{path}"/></svg>\n'
    )


def main():
    f = font()
    path, box = outline(f)
    for name, ink in (("wordmark", INK), ("wordmark-night", INK_NIGHT)):
        svg, _, _ = wordmark(path, box, ink)
        (OUT / f"{name}.svg").write_text(svg, encoding="utf-8")
    for name, ink in (("lockup", INK), ("lockup-night", INK_NIGHT)):
        (OUT / f"{name}.svg").write_text(lockup(path, box, ink), encoding="utf-8")
    print("wrote", sorted(p.name for p in OUT.glob("*.svg")))


if __name__ == "__main__":
    main()
