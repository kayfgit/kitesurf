"""Makes the pictures in the README out of Kitesurf's own windows and drawings, without using the screen.

    pip install pillow
    python docs/make-pictures.py

settings.png is the settings window as a test draws it. demo.gif is examples/demo.rs playing demo.txt.
"""

import os
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

DOCS = Path(__file__).parent
ROOT = DOCS.parent


def settings(page: str) -> None:
    """One page, with the round corners and the thin line that Windows adds."""
    with tempfile.TemporaryDirectory() as folder:
        test = ["cargo", "test", "--bin", "kitesurf", "works_with_the_mouse"]
        subprocess.run(test, cwd=ROOT, env=os.environ | {"KITESURF_PICTURES": folder}, check=True, capture_output=True)
        picture = Image.open(Path(folder) / f"settings-{page}.ppm").convert("RGB")
        picture.load()
    wide, tall = picture.size
    shape, line = (Image.new("L", (wide * 2, tall * 2)) for _ in range(2))
    ImageDraw.Draw(shape).rounded_rectangle((0, 0, wide * 2 - 1, tall * 2 - 1), 44, fill=255)
    ImageDraw.Draw(line).rounded_rectangle((1, 1, wide * 2 - 2, tall * 2 - 2), 44, outline=255, width=5)
    picture.paste((0x33, 0x33, 0x33), (0, 0), line.resize(picture.size))
    picture.putalpha(shape.resize(picture.size))
    picture.save(DOCS / "settings.png", optimize=True)


def demo() -> None:
    size, small = (1920, 1200), (960, 600)
    step = 50  # thousandths of a second, as in demo.rs
    one = size[0] * size[1] * 3
    play = subprocess.Popen(["cargo", "run", "--release", "--example", "demo"], cwd=ROOT, stdout=subprocess.PIPE)
    frames, times = [], []
    while len(data := play.stdout.read(one)) == one:
        frame = Image.frombytes("RGB", size, data).resize(small, Image.Resampling.BOX)
        if frames and frame.tobytes() == frames[-1].tobytes():
            times[-1] += step
        else:
            frames.append(frame)
            times.append(step)
    assert play.wait() == 0 and frames, "examples/demo.rs didn't finish"
    times[-1] = 2500  # to look at the finished drawing

    # One set of colors for all of it, or they would flicker. The large areas keep exactly theirs.
    count = {}
    for frame in frames[::4] + frames[-1:]:
        for times_seen, color in frame.getcolors(1 << 24):
            count[color] = count.get(color, 0) + times_seen
    common = sorted(count, key=count.get, reverse=True)[:4000]
    strip = Image.new("RGB", (len(common), 1))
    strip.putdata(common)
    rest = strip.quantize(224, method=Image.Quantize.MEDIANCUT).getpalette()[: 224 * 3]
    colors = Image.new("P", (1, 1))
    colors.putpalette([part for color in common[:32] for part in color] + rest)
    flat = [frame.quantize(palette=colors, dither=Image.Dither.NONE) for frame in frames]
    flat[0].save(DOCS / "demo.gif", save_all=True, append_images=flat[1:], duration=times, loop=0, optimize=False)


settings("mouse")
demo()
for name in ("settings.png", "demo.gif"):
    print(f"{name}: {(DOCS / name).stat().st_size / 1e6:.2f} MB")
