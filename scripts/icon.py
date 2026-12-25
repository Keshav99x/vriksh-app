"""Draws the icon of Vriksh: a white tree on a solid black squircle, transparent outside.

Run it from the folder of the project with a Python that has Pillow. It writes assets/logo/icon.svg,
icon-small.svg and vriksh.ico. Small sizes have a drawing of their own, with thicker lines."""

import io
import re
import struct
from math import copysign, cos, pi, sin
from pathlib import Path

from PIL import Image, ImageDraw

LOGO = Path("assets/logo")
SIDE = 1024
# Every size that Windows asks for, with the drawing and how much of the icon the tree takes.
SIZES = [(16, "small", 0.84), (20, "small", 0.84), (24, "small", 0.82), (32, "small", 0.80), (40, "small", 0.78), (48, "small", 0.76), (64, "large", 0.74), (128, "large", 0.74), (256, "large", 0.74)]
MARKS = {"small": "mark-white-small.svg", "large": "mark-white.svg"}


def squircle(side, edge=0.0, power=5.0, steps=720):
    """A true superellipse: |x|^5 + |y|^5 = 1."""
    half = side / 2
    points = []
    for i in range(steps):
        a = 2 * pi * i / steps
        x, y = (copysign(abs(f(a)) ** (2 / power), f(a)) for f in (cos, sin))
        points.append((half + (half - edge) * x, half + (half - edge) * y))
    return points


def read(mark):
    """The lines, the drop at the foot and the dots of a tree."""
    text = (LOGO / mark).read_text(encoding="utf8")
    width = float(re.search(r'stroke-width="([\d.]+)"', text)[1])
    paths = re.findall(r'<path[^>]*? d="([^"]+)"', text)
    lines = []
    for path in paths:
        for kind, given in re.findall(r"([MCLVHZ])([^MCLVHZ]*)", path):
            n = [float(x) for x in re.findall(r"-?[\d.]+", given)]
            if kind == "M":
                lines.append([(n[0], n[1])])
            elif kind == "C":
                for at in range(0, len(n), 6):
                    a, b, c, d = lines[-1][-1], n[at:at + 2], n[at + 2:at + 4], n[at + 4:at + 6]
                    for i in range(1, 61):
                        t = i / 60
                        lines[-1].append(tuple((1 - t) ** 3 * a[k] + 3 * (1 - t) ** 2 * t * b[k] + 3 * (1 - t) * t * t * c[k] + t ** 3 * d[k] for k in (0, 1)))
            elif kind == "L":
                lines[-1] += [(n[i], n[i + 1]) for i in range(0, len(n), 2)]
            elif kind == "V":
                lines[-1].append((lines[-1][-1][0], n[0]))
            elif kind == "Z":
                lines[-1].append(lines[-1][0])
    dots = [tuple(map(float, dot)) for dot in re.findall(r'<circle cx="([\d.]+)" cy="([\d.]+)" r="([\d.]+)"', text)]
    return width, lines, "small" in mark, dots


def move(mark, part):
    """Puts the tree in the middle, as high as `part` of the icon."""
    width, lines, _, dots = mark
    top = min(y - r for _, y, r in dots)
    foot = max(y for line in lines for _, y in line) + width / 2 * 0.9
    left, right = min(x - r for x, _, r in dots), max(x + r for x, _, r in dots)
    scale = part * SIDE / (foot - top)
    return scale, SIDE / 2 - scale * (left + right) / 2, SIDE / 2 - scale * (top + foot) / 2


def picture(size, mark, part):
    big = size * max(8, 2048 // size)
    image = Image.new("L", (big, big), 0)
    ImageDraw.Draw(image).polygon(squircle(big), fill=255)
    shape = image.resize((size, size), Image.Resampling.BOX)
    tree = Image.new("L", (big, big), 0)
    draw = ImageDraw.Draw(tree)
    width, lines, full, dots = read(MARKS[mark])
    scale, dx, dy = move((width, lines, full, dots), part)
    if size <= 24:
        # The stem then fills one column of pixels, not half of two.
        dx += SIDE / size / 2
    unit = big / SIDE
    put = lambda p: ((p[0] * scale + dx) * unit, (p[1] * scale + dy) * unit)
    # A line of less than a pixel looks grey.
    thick = max(width * scale, 1.05 * SIDE / size) * unit
    for line in lines:
        at = [put(p) for p in line]
        draw.line(at, fill=255, width=round(thick))
        # Pillow leaves small gaps where a line bends.
        for x, y in at if line[0] == line[-1] else at[1:-1]:
            draw.ellipse([x - thick / 2, y - thick / 2, x + thick / 2, y + thick / 2], fill=255)
        if full and line[0] == line[-1]:
            draw.polygon(at, fill=255)
    for x, y, r in dots:
        (x, y), r = put((x, y)), r * scale * unit
        draw.ellipse([x - r, y - r, x + r, y + r], fill=255)
    tree = tree.resize((size, size), Image.Resampling.BOX)
    image = Image.merge("RGBA", [tree, tree, tree, shape])
    return image


def svg(name, mark, part):
    text = (LOGO / MARKS[mark]).read_text(encoding="utf8")
    inside = re.search(r"<svg[^>]*>(.*?)(?:<metadata>.*)?</svg>", text, re.S)[1]
    scale, dx, dy = move(read(MARKS[mark]), part)
    edge = "L".join(f"{x:.1f} {y:.1f}" for x, y in squircle(SIDE, steps=240))
    (LOGO / name).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SIDE} {SIDE}"><path d="M{edge}Z"/>'
        f'<g transform="translate({dx:.2f} {dy:.2f}) scale({scale:.4f})">{inside}</g></svg>\n',
        encoding="utf8", newline="\n")


def main():
    pictures = []
    for size, mark, part in SIZES:
        file = io.BytesIO()
        picture(size, mark, part).save(file, "PNG", optimize=True)
        pictures.append((size, file.getvalue()))
    at = 6 + 16 * len(pictures)
    head, body = struct.pack("<HHH", 0, 1, len(pictures)), b""
    for size, data in pictures:
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), at + len(body))
        body += data
    (LOGO / "vriksh.ico").write_bytes(head + body)
    svg("icon.svg", "large", 0.74)
    svg("icon-small.svg", "small", 0.82)


if __name__ == "__main__":
    main()
