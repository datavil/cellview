"""Draws cellview's mark: three clusters of cells on a sheet of paper.

    python assets/logo.py        (needs Pillow; on a Mac also writes the .icns)

Writes mark.svg and mark.png for inside the window, and icon.png, cellview.ico and
cellview.icns for the systems. document.icns is what Finder shows for a file cellview opens.
"""

import math
import random
import shutil
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).parent
INK, BLUE, RED, PAPER = "#1c1b19", "#2485f1", "#e4572e", "#fbfaf7"
EDGE = "#b9b5aa"


def cells():
    """Centres and radii in a unit square, no two touching: always the same ones."""
    pick = random.Random(7)
    out = []
    for color, (cx, cy), reach, count in (
        (BLUE, (0.37, 0.33), 0.27, 8),
        (INK, (0.72, 0.66), 0.21, 5),
        (RED, (0.25, 0.80), 0.13, 3),
    ):
        made = 0
        for _ in range(20000):
            if made == count:
                break
            angle, far = pick.random() * math.tau, reach * math.sqrt(pick.random())
            r = 0.092 - 0.026 * far / reach
            x, y = cx + far * math.cos(angle), cy + far * math.sin(angle)
            if any(math.hypot(x - a, y - b) < r + s + 0.018 for a, b, s, _ in out):
                continue
            if not (r < x < 1 - r and r < y < 1 - r):
                continue
            out.append((x, y, r, color))
            made += 1
    return out


def draw(size, page=False):
    big = size * 4
    image = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)
    inset, span = 0, big
    if page:
        # The shape and margin macOS gives an icon: 824 of 1024, corners of 185.
        edge = big * 100 / 1024
        pen.rounded_rectangle((edge, edge, big - edge, big - edge), big * 185 / 1024, fill=PAPER)
        inset, span = big * 0.2, big * 0.6
    for x, y, r, color in cells():
        x, y, r = inset + x * span, inset + y * span, r * span
        pen.ellipse((x - r, y - r, x + r, y + r), fill=color)
    return image.resize((size, size), Image.LANCZOS)


def draw_document(size):
    """A sheet with a folded corner and the mark on it, as macOS draws a document."""
    big = size * 4
    image = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)
    # Edges on whole pixels of the small icon, or they blur.
    left, top, fold = (4 * round(size * part) for part in (0.14, 0.05, 0.21))
    right, bottom = big - left, big - top
    line = 4 * max(1, round(size / 170))
    corner = big * 0.035

    # A line around it, as white paper is unseen in a white window.
    pen.rounded_rectangle((left, top, right - 1, bottom - 1), corner, fill=EDGE)
    inside = (left + line, top + line, right - line - 1, bottom - line - 1)
    pen.rounded_rectangle(inside, max(corner - line, 0), fill=PAPER)
    # The corner is cut off, and what was folded over lies on the sheet.
    pen.polygon([(right - fold, top), (right, top), (right, top + fold)], fill=(0, 0, 0, 0))
    pen.polygon([(right - fold, top), (right - fold, top + fold), (right - 1, top + fold)], fill=EDGE)

    if size <= 16:
        # Single cells would be a blur here, so each cluster is one dot.
        for x, y, r, color in ((6.0, 6.5, 2.0, BLUE), (10.0, 10.5, 2.0, INK), (5.5, 11.5, 1.5, RED)):
            x, y, r = (v * big / 16 for v in (x, y, r))
            pen.ellipse((x - r, y - r, x + r - 1, y + r - 1), fill=color)
    else:
        span = big * 0.60
        across, down = (big - span) / 2, big * 0.29
        for x, y, r, color in cells():
            x, y, r = across + x * span, down + y * span, r * span
            pen.ellipse((x - r, y - r, x + r, y + r), fill=color)
    return image.resize((size, size), Image.LANCZOS)


def write_icns(name, picture):
    """Every size macOS asks for, each drawn for itself by `picture`."""
    with tempfile.TemporaryDirectory() as folder:
        sheet = Path(folder) / f"{name}.iconset"
        sheet.mkdir()
        for n in (16, 32, 128, 256, 512):
            picture(n).save(sheet / f"icon_{n}x{n}.png")
            picture(2 * n).save(sheet / f"icon_{n}x{n}@2x.png")
        subprocess.run(["iconutil", "-c", "icns", sheet, "-o", HERE / f"{name}.icns"], check=True)


def main():
    dots = "\n".join(
        f'  <circle cx="{x * 100:.2f}" cy="{y * 100:.2f}" r="{r * 100:.2f}" fill="{c}"/>'
        for x, y, r, c in cells()
    )
    (HERE / "mark.svg").write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">\n{dots}\n</svg>\n'
    )
    draw(104).save(HERE / "mark.png")
    # Ink is unseen on a dark page.
    global INK
    INK = "#e9e6de"
    draw(104).save(HERE / "mark-dark.png")
    INK = "#1c1b19"
    draw(1024, page=True).save(HERE / "icon.png")
    draw(256, page=True).save(
        HERE / "cellview.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)]
    )
    if shutil.which("iconutil"):
        write_icns("cellview", lambda n: draw(n, page=True))
        write_icns("document", draw_document)


if __name__ == "__main__":
    main()
