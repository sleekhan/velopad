#!/usr/bin/env python3
"""Generate a clean macOS DMG drag-to-Applications background image for VeloPad."""
import os
import sys
from PIL import Image, ImageDraw


def make_dmg_background(output_path: str) -> None:
    w, h = 640, 400
    img = Image.new("RGBA", (w, h), (18, 24, 42, 255))
    px = img.load()
    for y in range(h):
        t = y / float(h - 1)
        r = int(22 * (1 - t) + 12 * t)
        g = int(30 * (1 - t) + 16 * t)
        b = int(54 * (1 - t) + 32 * t)
        for x in range(w):
            px[x, y] = (r, g, b, 255)

    draw = ImageDraw.Draw(img)

    # Signature VeloPad top electric-cyan accent bar
    draw.rectangle([0, 0, w, 4], fill=(56, 189, 248, 255))

    # Subtle rounded drop zones for VeloPad.app (left) and Applications (right)
    draw.rounded_rectangle([88, 118, 232, 272], radius=18, outline=(72, 98, 145, 145), width=2)
    draw.rounded_rectangle([408, 118, 552, 272], radius=18, outline=(56, 189, 248, 185), width=2)

    # Crisp arrow in center pointing right (VeloPad.app -> Applications)
    cy = 192
    draw.rounded_rectangle([268, cy - 6, 354, cy + 6], radius=6, fill=(56, 189, 248, 235))
    draw.polygon(
        [(344, cy - 22), (380, cy), (344, cy + 22)],
        fill=(56, 189, 248, 235),
    )

    os.makedirs(os.path.dirname(output_path), exist_ok=True)
    img.save(output_path, format="PNG")
    print(f"Generated DMG background: {output_path}")


if __name__ == "__main__":
    out = sys.argv[1] if len(sys.argv) > 1 else "dist/dmg_bg.png"
    make_dmg_background(out)
