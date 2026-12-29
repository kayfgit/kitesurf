"""Draws Kitesurf's icon: docs/icon.svg for the README and Kitesurf.ico for Windows.

Run `python docs/make-icon.py` after changing the shapes below. Needs Pillow.
"""

from pathlib import Path

from PIL import Image, ImageDraw

TILE, SHAPE = "#000000", "#ffffff"
# On a 256 x 256 grid: a kite pulling a rider on a board.
CORNER = 58
# The kite's outer and inner edges, each a curve with one control point, from tip to tip.
OUTER = ((34, 118), (104, -10), (222, 78))
INNER = ((222, 78), (122, 52), (34, 118))
RIDER = (150, 180)
LINES = 7
BOARD = ((104, 216), (200, 196))
BOARD_WIDTH = 20

ROOT = Path(__file__).resolve().parent.parent
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]


def svg() -> str:
    (ax, ay), (bx, by), (cx, cy) = OUTER
    (_, _), (dx, dy), (_, _) = INNER
    (x, y), ((p, q), (r, s)) = RIDER, BOARD
    stroke = f'stroke="{SHAPE}" stroke-linecap="round" stroke-linejoin="round"'
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <rect width="256" height="256" rx="{CORNER}" fill="{TILE}"/>
  <path d="M{ax} {ay}Q{bx} {by} {cx} {cy}Q{dx} {dy} {ax} {ay}Z" fill="{SHAPE}" {stroke} stroke-width="8"/>
  <path d="M{ax} {ay}L{x} {y}L{cx} {cy}" fill="none" {stroke} stroke-width="{LINES}"/>
  <path d="M{p} {q}L{r} {s}" fill="none" {stroke} stroke-width="{BOARD_WIDTH}"/>
</svg>
"""


def curve(points: tuple) -> list:
    (ax, ay), (bx, by), (cx, cy) = points
    steps = [i / 48 for i in range(49)]
    return [
        ((1 - t) ** 2 * ax + 2 * t * (1 - t) * bx + t * t * cx, (1 - t) ** 2 * ay + 2 * t * (1 - t) * by + t * t * cy)
        for t in steps
    ]


def render(size: int) -> Image.Image:
    k = 8 * size / 256
    image = Image.new("RGBA", (size * 8, size * 8), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((0, 0, size * 8 - 1, size * 8 - 1), CORNER * k, fill=TILE)

    def line(points: list, width: float) -> None:
        points = [(x * k, y * k) for x, y in points]
        draw.line(points, fill=SHAPE, width=round(width * k), joint="curve")
        for x, y in points:
            r = width * k / 2
            draw.ellipse((x - r, y - r, x + r, y + r), fill=SHAPE)

    kite = curve(OUTER) + curve(INNER)
    draw.polygon([(x * k, y * k) for x, y in kite], fill=SHAPE)
    line(kite, 8)
    # Thin lines would vanish in the small sizes.
    line([OUTER[0], RIDER, OUTER[2]], max(LINES, 256 / size * 0.9))
    line(list(BOARD), BOARD_WIDTH)
    return image.resize((size, size), Image.Resampling.LANCZOS)


if __name__ == "__main__":
    (ROOT / "docs" / "icon.svg").write_text(svg(), encoding="utf-8", newline="\n")
    images = [render(size) for size in SIZES]
    images[-1].save(ROOT / "Kitesurf.ico", sizes=[(s, s) for s in SIZES], append_images=images[:-1])
