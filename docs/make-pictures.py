"""Makes the pictures in the README out of Kitesurf's own windows and drawings, without using the screen.

    pip install pillow
    python docs/make-pictures.py

settings.png, history.png and box.png are the windows as a test draws them. demo.gif is examples/demo.rs playing demo.txt.
"""

import os
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

DOCS = Path(__file__).parent
ROOT = DOCS.parent


def drawn(folder: str, name: str) -> Image.Image:
    """What a test drew, with its corners see-through."""
    (file,) = Path(folder).glob(f"{name}-*.rgba")
    size = tuple(int(part) for part in file.stem.rsplit("-", 1)[1].split("x"))
    return Image.frombuffer("RGBa", size, file.read_bytes(), "raw", "RGBa", 0, 1).convert("RGBA")


def framed(page: Image.Image) -> Image.Image:
    """A window with the round corners and the thin line that Windows adds."""
    wide, tall = page.size
    shape, line = (Image.new("L", (wide * 2, tall * 2)) for _ in range(2))
    ImageDraw.Draw(shape).rounded_rectangle((0, 0, wide * 2 - 1, tall * 2 - 1), 44, fill=255)
    ImageDraw.Draw(line).rounded_rectangle((1, 1, wide * 2 - 2, tall * 2 - 2), 44, outline=255, width=5)
    page = page.convert("RGB")
    page.paste((0x33, 0x33, 0x33), (0, 0), line.resize(page.size))
    page.putalpha(shape.resize(page.size))
    return page


def windows() -> None:
    with tempfile.TemporaryDirectory() as folder:
        tests = ["works_with_the_mouse", "can_look_different", "a_long_command", "shows_what_was_said"]
        test = ["cargo", "test", "--bin", "kitesurf", "--", *tests]
        subprocess.run(test, cwd=ROOT, env=os.environ | {"KITESURF_PICTURES": folder}, check=True, capture_output=True)
        settings, history = drawn(folder, "settings-mouse"), drawn(folder, "history-list")
        names = ("box-ready", "box-working", "command-cut", "look-white", "look-blue", "look-framed")
        boxes = [drawn(folder, name) for name in names]

    framed(settings).save(DOCS / "settings.png", optimize=True)
    # Up to the line below the last request that's all there.
    framed(history.crop((0, 0, history.width, 1208))).save(DOCS / "history.png", optimize=True)

    # The box: as it is, and in other looks.
    gap = 28
    sheet = Image.new("RGBA", (boxes[0].width, sum(box.height + gap for box in boxes) - gap))
    top = 0
    for box in boxes:
        sheet.alpha_composite(box, (0, top))
        top += box.height + gap
    sheet.save(DOCS / "box.png", optimize=True)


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


windows()
demo()
for name in ("settings.png", "history.png", "box.png", "demo.gif"):
    print(f"{name}: {(DOCS / name).stat().st_size / 1e6:.2f} MB")
