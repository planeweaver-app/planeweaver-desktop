#!/usr/bin/env python3
"""Draw the campaign icon presets shipped in assets/campaign-icons/.

The presets are deliberately simple flat marks: a campaign is a project, and
its icon is read at 32 px in the rail. Each one is drawn at four times the
shipped size and reduced with a Lanczos filter, which is enough anti-aliasing
for the curved shapes without shipping a drawing application.

Run from the repository root:

    python3 tools/dev/generate-campaign-icons.py

It rewrites the ten PNGs and nothing else. The committed files are the source
of truth; this script exists so they can be regenerated and reviewed.
"""

from pathlib import Path

from PIL import Image, ImageDraw

SIZE = 256
SCALE = 4
CANVAS = SIZE * SCALE
OUT = Path(__file__).resolve().parents[2] / "assets" / "campaign-icons"


def canvas():
    image = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    return image, ImageDraw.Draw(image)


def poly(draw, points, fill, outline=None, width=0):
    draw.polygon([(x * SCALE, y * SCALE) for x, y in points], fill=fill,
                 outline=outline, width=width * SCALE)


def box(draw, xy, radius, fill, outline=None, width=0):
    x0, y0, x1, y1 = (value * SCALE for value in xy)
    draw.rounded_rectangle((x0, y0, x1, y1), radius=radius * SCALE,
                           fill=fill, outline=outline, width=width * SCALE)


def ellipse(draw, xy, fill, outline=None, width=0):
    x0, y0, x1, y1 = (value * SCALE for value in xy)
    draw.ellipse((x0, y0, x1, y1), fill=fill, outline=outline,
                 width=width * SCALE)


def line(draw, points, fill, width):
    draw.line([(x * SCALE, y * SCALE) for x, y in points], fill=fill,
              width=width * SCALE, joint="curve")


def tower():
    image, d = canvas()
    # A mid-tone silhouette with a light rim: the tower is read at 32 px on a
    # dark rail tile as often as on a light one, and a near-black fill lost
    # its shape on the dark tile.
    stone, dark, light = (138, 146, 162, 255), (96, 103, 118, 255), (226, 230, 238, 255)
    box(d, (72, 96, 184, 210), 6, stone)
    box(d, (40, 120, 92, 210), 5, dark)
    box(d, (164, 120, 216, 210), 5, dark)
    for left in (40, 164):
        for step in range(2):
            box(d, (left + step * 28, 100, left + step * 28 + 18, 126), 2, dark)
    for step in range(4):
        box(d, (80 + step * 26, 82, 80 + step * 26 + 16, 110), 2, stone)
    box(d, (78, 150, 178, 210), 3, dark)
    box(d, (110, 162, 146, 210), 14, (36, 39, 46, 255))
    for y in (128, 148):
        line(d, [(88, y), (168, y)], light, 3)
    return image


def book():
    image, d = canvas()
    cover, page, gold = (43, 76, 140, 255), (238, 226, 199, 255), (216, 168, 74, 255)
    box(d, (54, 46, 202, 210), 10, cover)
    box(d, (70, 58, 186, 198), 6, page)
    line(d, [(128, 64), (128, 192)], (198, 184, 156, 255), 4)
    for y in (86, 110, 134, 158):
        line(d, [(86, y), (118, y)], (168, 152, 124, 255), 4)
        line(d, [(138, y), (170, y)], (168, 152, 124, 255), 4)
    box(d, (84, 168, 172, 182), 4, gold)
    return image


def skull():
    image, d = canvas()
    bone, shade = (232, 226, 208, 255), (188, 180, 160, 255)
    box(d, (64, 54, 192, 176), 56, bone)
    box(d, (86, 166, 170, 204), 12, shade)
    ellipse(d, (88, 92, 122, 128), (38, 38, 42, 255))
    ellipse(d, (134, 92, 168, 128), (38, 38, 42, 255))
    poly(d, [(124, 120), (132, 120), (128, 142)], (38, 38, 42, 255))
    for x in (102, 124, 146):
        box(d, (x, 168, x + 12, 198), 3, (38, 38, 42, 255))
    line(d, [(64, 72), (86, 60)], bone, 6)
    return image


def tree():
    image, d = canvas()
    trunk, leaf, leaf_dark = (110, 74, 46, 255), (74, 150, 84, 255), (52, 116, 64, 255)
    box(d, (114, 132, 142, 214), 6, trunk)
    ellipse(d, (44, 70, 132, 160), leaf_dark)
    ellipse(d, (124, 70, 212, 160), leaf_dark)
    ellipse(d, (78, 34, 178, 142), leaf)
    ellipse(d, (58, 92, 138, 166), leaf)
    ellipse(d, (118, 92, 198, 166), leaf)
    line(d, [(128, 150), (150, 176)], trunk, 7)
    return image


def eye():
    image, d = canvas()
    outer, iris, pupil, glint = (26, 38, 54, 255), (58, 168, 176, 255), (22, 28, 36, 255), (236, 248, 248, 255)
    poly(d, [(28, 128), (84, 78), (172, 78), (228, 128), (172, 178), (84, 178)], outer)
    ellipse(d, (70, 84, 186, 172), iris)
    ellipse(d, (102, 100, 154, 156), pupil)
    ellipse(d, (118, 108, 134, 124), glint)
    line(d, [(52, 102), (78, 86)], (120, 150, 160, 255), 5)
    return image


def star():
    image, d = canvas()
    gold, shade = (240, 190, 72, 255), (196, 140, 38, 255)
    import math

    def star_points(cx, cy, outer, inner):
        return [
            (
                cx + (outer if index % 2 == 0 else inner)
                * math.cos(-math.pi / 2 + index * math.pi / 5),
                cy + (outer if index % 2 == 0 else inner)
                * math.sin(-math.pi / 2 + index * math.pi / 5),
            )
            for index in range(10)
        ]

    poly(d, star_points(131, 132, 96, 42), shade)
    poly(d, star_points(128, 128, 94, 41), gold)
    return image


def die():
    image, d = canvas()
    face, edge, pip = (242, 240, 232, 255), (196, 192, 182, 255), (44, 46, 52, 255)
    box(d, (52, 52, 204, 204), 26, face, edge, 4)
    box(d, (66, 66, 190, 190), 20, (250, 249, 244, 255))
    for x, y in ((92, 92), (164, 92), (128, 128), (92, 164), (164, 164)):
        ellipse(d, (x - 12, y - 12, x + 12, y + 12), pip)
    return image


def flame():
    image, d = canvas()
    outer, inner, core = (222, 92, 42, 255), (244, 156, 52, 255), (252, 220, 120, 255)
    poly(d, [(128, 24), (172, 84), (166, 116), (200, 148), (188, 184), (150, 214),
             (128, 224), (100, 210), (70, 178), (62, 140), (86, 108), (96, 76)], outer)
    poly(d, [(128, 96), (158, 136), (152, 170), (128, 196), (104, 176), (98, 146)], inner)
    poly(d, [(128, 140), (142, 160), (136, 184), (128, 192), (118, 180), (116, 158)], core)
    return image


def shield():
    image, d = canvas()
    steel, edge, mark = (72, 96, 132, 255), (46, 62, 86, 255), (214, 222, 232, 255)
    poly(d, [(128, 34), (204, 62), (196, 142), (170, 188), (128, 218), (86, 188),
             (60, 142), (52, 62)], edge)
    poly(d, [(128, 48), (190, 72), (183, 138), (160, 178), (128, 202), (96, 178),
             (73, 138), (66, 72)], steel)
    poly(d, [(128, 78), (154, 126), (128, 174), (102, 126)], mark)
    line(d, [(128, 78), (128, 174)], steel, 7)
    return image


def map():
    image, d = canvas()
    parchment, fold, ink, route = (232, 214, 174, 255), (204, 184, 144, 255), (120, 96, 64, 255), (188, 72, 58, 255)
    poly(d, [(42, 70), (96, 52), (160, 72), (214, 54), (214, 186), (160, 204),
             (96, 184), (42, 202)], parchment)
    line(d, [(96, 52), (96, 184)], fold, 5)
    line(d, [(160, 72), (160, 204)], fold, 5)
    line(d, [(78, 148), (112, 120), (146, 150), (182, 104)], route, 6)
    for x, y in ((78, 148), (182, 104)):
        ellipse(d, (x - 7, y - 7, x + 7, y + 7), ink)
    return image


ICONS = {
    "tower": tower,
    "book": book,
    "skull": skull,
    "tree": tree,
    "eye": eye,
    "star": star,
    "die": die,
    "flame": flame,
    "shield": shield,
    "map": map,
}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for name, draw in ICONS.items():
        image = draw().resize((SIZE, SIZE), Image.LANCZOS)
        path = OUT / f"{name}.png"
        image.save(path, "PNG", optimize=True)
        print(f"{path} ({path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
