"""Draws Wingsuit's icon: docs/icon.svg for the README and Wingsuit.ico for Windows.

Run `python docs/make-icon.py` after changing the shapes below. Needs Pillow.
"""

from pathlib import Path

from PIL import Image, ImageDraw

TILE, SUIT = "#000000", "#ffffff"
# On a 256 x 256 grid: someone in a wingsuit, seen from above.
CORNER = 58
HEAD = (128, 60, 19)
BODY = [(28, 112), (108, 88), (148, 88), (228, 112), (170, 166), (188, 212), (128, 188), (68, 212), (86, 166)]

ROOT = Path(__file__).resolve().parent.parent
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]


def svg() -> str:
    body = " ".join(f"{x},{y}" for x, y in BODY)
    x, y, r = HEAD
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <rect width="256" height="256" rx="{CORNER}" fill="{TILE}"/>
  <circle cx="{x}" cy="{y}" r="{r}" fill="{SUIT}"/>
  <polygon points="{body}" fill="{SUIT}" stroke="{SUIT}" stroke-width="8" stroke-linejoin="round"/>
</svg>
"""


def render(size: int) -> Image.Image:
    k = 8 * size / 256
    image = Image.new("RGBA", (size * 8, size * 8), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((0, 0, size * 8 - 1, size * 8 - 1), CORNER * k, fill=TILE)
    x, y, r = (value * k for value in HEAD)
    draw.ellipse((x - r, y - r, x + r, y + r), fill=SUIT)
    body = [(x * k, y * k) for x, y in BODY]
    draw.polygon(body, fill=SUIT)
    draw.line([*body, body[0], body[1]], fill=SUIT, width=round(8 * k), joint="curve")
    return image.resize((size, size), Image.Resampling.LANCZOS)


if __name__ == "__main__":
    (ROOT / "docs" / "icon.svg").write_text(svg(), encoding="utf-8", newline="\n")
    images = [render(size) for size in SIZES]
    images[-1].save(ROOT / "Wingsuit.ico", sizes=[(s, s) for s in SIZES], append_images=images[:-1])
