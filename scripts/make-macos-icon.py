#!/usr/bin/env python3
"""Regenerates assets/icon/memocho.icns from the SVG files beside it.

Needs ImageMagick with librsvg, and Pillow. The notebook's body becomes the
824 px square, centred in 1024, of macOS icons; the rings stick out above it.
The two smallest have drawings of their own.
"""

import io
import subprocess
from pathlib import Path

from PIL import Image

ICON = Path(__file__).resolve().parent.parent / "assets/icon"
# The body in the SVG is 224 wide, centred at (128, 136) of a 256 canvas.
SCALE = 824 / 1024 * 256 / 224
PLACE = f'<g transform="translate(128 128) scale({SCALE:.5f}) translate(-128 -136)">'

svg = (ICON / "memocho.svg").read_text()
svg = svg.replace("</defs>", "</defs>" + PLACE, 1)
svg = svg.replace("<metadata>", "</g><metadata>", 1)
assert PLACE in svg and "</g><metadata>" in svg


def render(size: int) -> Image.Image:
    if size <= 32:
        sized = (ICON / f"memocho-{size}.svg").read_text()
    else:
        sized = svg.replace('width="1024" height="1024"', f'width="{size}" height="{size}"', 1)
    png = subprocess.run(
        ["magick", "-background", "none", "svg:-", "png32:-"],
        input=sized.encode(),
        stdout=subprocess.PIPE,
        check=True,
    ).stdout
    image = Image.open(io.BytesIO(png)).convert("RGBA")
    assert image.size == (size, size)
    return image


# Each size is drawn from the vectors, not shrunk from the largest.
images = [render(size) for size in (1024, 512, 256, 128, 64, 32, 16)]
images[0].save(ICON / "memocho.icns", append_images=images[1:])
