#!/usr/bin/env python3
"""Render a PNG preview of a built map (shapes, label points, edges) for review.

    tools/mapbuild/.venv/bin/python -I tools/mapbuild/preview.py maps/us-states.json out.png [--scale 1.5]
"""
import argparse
import json
import os

from PIL import Image, ImageDraw

PALETTE = [(141, 211, 199), (255, 255, 179), (190, 186, 218), (251, 128, 114), (128, 177, 211),
           (253, 180, 98), (179, 222, 105), (252, 205, 229), (217, 217, 217), (188, 128, 189)]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("map")
    ap.add_argument("png")
    ap.add_argument("--scale", type=float, default=1.5)
    a = ap.parse_args()
    m = json.load(open(a.map, encoding="utf-8"))
    shapes_path = a.map[:-5] + ".shapes.json"
    s = a.scale
    img = Image.new("RGB", (int(m["width"] * s), int(m["height"] * s)), (235, 242, 250))
    d = ImageDraw.Draw(img)
    terr = m["territories"]
    if os.path.exists(shapes_path):
        shapes = json.load(open(shapes_path))
        for t in shapes["territories"]:
            col = PALETTE[terr[t["id"]]["region"] % len(PALETTE)]
            for p in t["paths"]:
                d.polygon([(x * s, y * s) for x, y in p], fill=col, outline=(90, 90, 90))
    for a_, b_ in m["adjacency"]:
        ta, tb = terr[a_], terr[b_]
        cross = ta["region"] != tb["region"]
        d.line([(ta["x"] * s, ta["y"] * s), (tb["x"] * s, tb["y"] * s)],
               fill=(200, 0, 0) if cross else (40, 40, 40), width=1)
    for t in terr:
        x, y = t["x"] * s, t["y"] * s
        d.ellipse([x - 3, y - 3, x + 3, y + 3], fill=(0, 0, 0))
        d.text((x + 4, y - 5), t["name"].encode("ascii", "replace").decode(), fill=(0, 0, 0))
    img.save(a.png)


if __name__ == "__main__":
    main()
