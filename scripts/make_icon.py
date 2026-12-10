#!/usr/bin/env python3
"""Generate an original, Apple HIG-compliant macOS AppIcon.icns and embedded PNGs for VeloPad."""
import io
import os
import struct
import sys
from PIL import Image, ImageDraw, ImageFilter


def lerp_color(c1, c2, t: float):
    t = max(0.0, min(1.0, t))
    return (
        int(c1[0] + (c2[0] - c1[0]) * t),
        int(c1[1] + (c2[1] - c1[1]) * t),
        int(c1[2] + (c2[2] - c1[2]) * t),
        255,
    )


def make_master_1024() -> Image.Image:
    # Supersampled 2048x2048 canvas for razor-sharp curves and shadows
    s = 2048
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))

    # 1. macOS squircle base with VeloPad signature electric-indigo -> sapphire -> cyan gradient
    pad = int(s * 0.095)
    radius = int(s * 0.228)
    mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(mask).rounded_rectangle([pad, pad, s - pad, s - pad], radius=radius, fill=255)

    # Soft ambient drop shadow
    sh_mask = mask.filter(ImageFilter.GaussianBlur(radius=int(s * 0.022)))
    shadow = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 88), (0, int(s * 0.016)), sh_mask)
    img = Image.alpha_composite(img, shadow)

    # Smooth diagonal gradient (vibrant sky-cyan -> royal sapphire -> deep midnight indigo)
    grad = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    gpx = grad.load()
    c_tl = (56, 189, 248)   # electric sky cyan
    c_mid = (37, 99, 235)   # royal sapphire blue
    c_br = (22, 27, 74)     # deep midnight indigo
    span = float((s - 2 * pad) * 1.45)
    for y in range(pad, s - pad):
        dy = y - pad
        for x in range(pad, s - pad):
            t = (dy * 0.85 + (x - pad) * 0.60) / span
            if t < 0.50:
                gpx[x, y] = lerp_color(c_tl, c_mid, t / 0.50)
            else:
                gpx[x, y] = lerp_color(c_mid, c_br, (t - 0.50) / 0.50)

    bg = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    bg.paste(grad, (0, 0), mask)
    img = Image.alpha_composite(img, bg)

    # Subtle radial top specular glow for macOS glass depth
    glow = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse([int(s * 0.14), int(s * 0.03), int(s * 0.86), int(s * 0.54)], fill=(186, 235, 255, 50))
    glow = glow.filter(ImageFilter.GaussianBlur(radius=95))
    glow_clipped = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    glow_clipped.paste(glow, (0, 0), mask)
    img = Image.alpha_composite(img, glow_clipped)

    # Crisp glass inner rim
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle(
        [pad, pad, s - pad, s - pad],
        radius=radius,
        outline=(200, 235, 255, 92),
        width=int(s * 0.006),
    )

    # 2. Layered crisp code document sheet (frosted back sheet + bright front sheet)
    bl, bt, br, bb = int(s * 0.25), int(s * 0.19), int(s * 0.77), int(s * 0.78)
    back = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    ImageDraw.Draw(back).rounded_rectangle(
        [bl, bt, br, bb], radius=int(s * 0.055), fill=(210, 232, 255, 115)
    )
    img = Image.alpha_composite(img, back)

    # Front paper sheet with dog-ear corner fold + drop shadow
    fl, ft, fr, fb = int(s * 0.20), int(s * 0.22), int(s * 0.73), int(s * 0.82)
    fold = int(s * 0.125)

    paper_mask = Image.new("L", (s, s), 0)
    pm = ImageDraw.Draw(paper_mask)
    pm.rounded_rectangle([fl, ft, fr, fb], radius=int(s * 0.05), fill=255)
    pm.polygon([(fr - fold, ft - 2), (fr + 2, ft - 2), (fr + 2, ft + fold)], fill=0)

    psh = paper_mask.filter(ImageFilter.GaussianBlur(radius=30))
    sh_layer = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    sh_layer.paste((10, 18, 48, 130), (0, 22), psh)
    img = Image.alpha_composite(img, sh_layer)

    # Bright cool-white paper fill
    paper = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    paper.paste((248, 251, 255, 255), (0, 0), paper_mask)
    img = Image.alpha_composite(img, paper)

    draw = ImageDraw.Draw(img)
    # Folded corner triangle
    draw.polygon(
        [(fr - fold, ft), (fr - fold, ft + fold), (fr, ft + fold)],
        fill=(198, 218, 242, 255),
    )
    draw.line([(fr - fold, ft), (fr - fold, ft + fold), (fr, ft + fold)], fill=(158, 186, 222, 255), width=4)

    # Vertical gutter rail + syntax-colored code bars
    margin_x = fl + int(s * 0.088)
    draw.line([(margin_x, ft + int(s * 0.04)), (margin_x, fb - int(s * 0.04))], fill=(56, 152, 242, 105), width=5)

    line_y0 = ft + int(s * 0.13)
    line_step = int(s * 0.072)
    bar_h = int(s * 0.027)
    code_x0 = margin_x + int(s * 0.036)

    rows = [
        [(0.00, 0.11, (37, 99, 235)), (0.13, 0.14, (6, 162, 198))],
        [(0.03, 0.09, (124, 58, 237)), (0.14, 0.19, (234, 118, 48))],
        [(0.03, 0.15, (38, 52, 78)), (0.20, 0.12, (37, 99, 235))],
        [(0.06, 0.18, (16, 168, 132))],
        [(0.03, 0.12, (234, 118, 48)), (0.17, 0.13, (96, 112, 138))],
        [(0.00, 0.16, (38, 52, 78))],
    ]
    for i, segs in enumerate(rows):
        y = line_y0 + i * line_step
        draw.rounded_rectangle(
            [fl + int(s * 0.028), y + 4, margin_x - int(s * 0.020), y + bar_h - 4],
            radius=bar_h // 3,
            fill=(162, 178, 202, 220),
        )
        for off, w_frac, rgb in segs:
            x0 = code_x0 + int(s * off)
            x1 = min(fr - int(s * 0.045), x0 + int(s * w_frac))
            if x1 > x0 + 8:
                draw.rounded_rectangle([x0, y, x1, y + bar_h], radius=bar_h // 2, fill=rgb + (255,))

    # 3. Bold signature obsidian + electric-cyan "V" Velocity badge in bottom-right corner
    bx, by = int(s * 0.725), int(s * 0.725)
    br_badge = int(s * 0.180)

    bsh = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    ImageDraw.Draw(bsh).ellipse(
        [bx - br_badge, by - br_badge + 18, bx + br_badge, by + br_badge + 18],
        fill=(8, 14, 36, 165),
    )
    bsh = bsh.filter(ImageFilter.GaussianBlur(radius=26))
    img = Image.alpha_composite(img, bsh)

    draw = ImageDraw.Draw(img)
    draw.ellipse(
        [bx - br_badge, by - br_badge, bx + br_badge, by + br_badge],
        fill=(15, 23, 42, 255),
        outline=(248, 251, 255, 255),
        width=18,
    )
    draw.ellipse(
        [bx - br_badge + 20, by - br_badge + 20, bx + br_badge - 20, by + br_badge - 20],
        outline=(56, 189, 248, 210),
        width=8,
    )

    # Crisp aerodynamic "V" emblem (left white stroke + right electric-cyan velocity wing)
    vx_l = bx - int(s * 0.088)
    vx_r = bx + int(s * 0.088)
    vy_top = by - int(s * 0.072)
    vy_bot = by + int(s * 0.088)
    thick = int(s * 0.038)

    # Left arm of V (pure crisp white)
    left_arm = [
        (vx_l, vy_top),
        (vx_l + thick, vy_top),
        (bx + thick // 3, vy_bot),
        (bx - thick // 2, vy_bot),
    ]
    draw.polygon(left_arm, fill=(255, 255, 255, 255))

    # Right arm of V (glowing electric sky-cyan)
    right_arm = [
        (vx_r - thick, vy_top),
        (vx_r, vy_top),
        (bx + thick // 2, vy_bot),
        (bx - thick // 3, vy_bot),
    ]
    draw.polygon(right_arm, fill=(56, 212, 255, 255))

    # Subtle speed accent dash on top-right of V
    draw.rounded_rectangle(
        [vx_r - int(s * 0.015), vy_top - int(s * 0.018), vx_r + int(s * 0.025), vy_top + int(s * 0.008)],
        radius=8,
        fill=(147, 235, 255, 240),
    )

    return img.resize((1024, 1024), Image.Resampling.LANCZOS)


def build_icns(output_path: str, preview_png: str = None, embedded_png: str = None) -> None:
    master = make_master_1024()
    if preview_png:
        os.makedirs(os.path.dirname(preview_png), exist_ok=True)
        master.resize((256, 256), Image.Resampling.LANCZOS).save(preview_png, format="PNG")
    if embedded_png:
        os.makedirs(os.path.dirname(embedded_png), exist_ok=True)
        master.resize((128, 128), Image.Resampling.LANCZOS).save(embedded_png, format="PNG")

    specs = [
        (b"icp4", 16),
        (b"icp5", 32),
        (b"icp6", 64),
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic13", 256),
        (b"ic14", 512),
    ]

    chunks = bytearray()
    for ostype, size in specs:
        resized = master.resize((size, size), Image.Resampling.LANCZOS)
        buf = io.BytesIO()
        resized.save(buf, format="PNG")
        data = buf.getvalue()
        chunks.extend(ostype)
        chunks.extend(struct.pack(">I", len(data) + 8))
        chunks.extend(data)

    total_len = len(chunks) + 8
    os.makedirs(os.path.dirname(output_path) or ".", exist_ok=True)
    tmp_path = output_path + ".tmp"
    with open(tmp_path, "wb") as f:
        f.write(b"icns")
        f.write(struct.pack(">I", total_len))
        f.write(chunks)
    os.replace(tmp_path, output_path)
    print(f"Generated {output_path}")


if __name__ == "__main__":
    out_icns = sys.argv[1] if len(sys.argv) > 1 else "dist/AppIcon.icns"
    out_prev = sys.argv[2] if len(sys.argv) > 2 else None
    out_emb = sys.argv[3] if len(sys.argv) > 3 else None
    build_icns(out_icns, out_prev, out_emb)
