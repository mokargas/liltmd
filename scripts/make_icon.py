#!/usr/bin/env python3
"""Generate the Seemd icon set.

Deterministic, dependency-light (Pillow only) generator for every icon asset
shipped by the Seemd desktop app:

    assets/icons/seemd-{16,24,32,48,64,128,256,512,1024}.png
    assets/icons/seemd.ico    (16, 24, 32, 48, 64, 128, 256)
    assets/icons/seemd.icns   (ic07..ic14 plus icp4..icp6, PNG chunks)
    assets/icons/seemd.png    (256x256 copy used by Linux packaging)

Design: a persimmon squircle tile with transparent corners holding a single
folded paper ribbon "S". The ribbon is custom geometry (two circular bends
joined by a slanted middle run, with angled cut ends) rendered in ivory. At
the waist the ribbon folds over: the reverse side shows as a warm peach band
bounded by two diagonal creases that radiate from the inner corners, with a
subtle cast shadow and edge highlight. Strong negative space keeps the S
legible down to 16px. Everything is drawn at 4x supersampling and downsampled
with LANCZOS.

Usage:
    python scripts/make_icon.py
"""

from __future__ import annotations

import math
import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "assets" / "icons"

BASE = 1024
SUPERSAMPLE = 4
CANVAS = BASE * SUPERSAMPLE

SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]

# Persimmon tile.
TILE_TOP = (240, 111, 62)
TILE_BOTTOM = (214, 76, 40)
TILE_EXPONENT = 3.8

# Paper ribbon.
IVORY_LIGHT = (255, 250, 242)
IVORY_DEEP = (252, 236, 218)
PEACH_LIGHT = (255, 199, 160)
PEACH_DEEP = (242, 162, 118)
CREASE = (194, 108, 72)
HIGHLIGHT = (255, 234, 212)
SHADOW = (122, 36, 12)

# Ribbon geometry in 1024-space.
RIBBON_WIDTH = 168.0
BEND_RADIUS = 128.0
MIDDLE_SLANT_DEG = 15.0
MIDDLE_LENGTH = 170.0
BAR_LENGTH = 305.0
END_CUT_SLANT = RIBBON_WIDTH * 0.26
FOLD_START = 0.335
FOLD_END = 0.665
FOLD_CREASE_SLANT = RIBBON_WIDTH * 0.25


def px(value: float) -> int:
    return int(round(value * SUPERSAMPLE))


def squircle_polygon(steps: int = 720) -> list[tuple[int, int]]:
    """Continuous-curvature tile outline in supersampled coordinates."""
    points: list[tuple[int, int]] = []
    half = BASE / 2
    exponent = 2.0 / TILE_EXPONENT
    for i in range(steps):
        theta = 2.0 * math.pi * i / steps
        cos_t, sin_t = math.cos(theta), math.sin(theta)
        x = half + half * (1 if cos_t >= 0 else -1) * abs(cos_t) ** exponent
        y = half + half * (1 if sin_t >= 0 else -1) * abs(sin_t) ** exponent
        points.append((px(x), px(y)))
    return points


def build_path():
    """Sample the S spine as (x, y, tx, ty, arclength) in 1024-space.

    The path is top bar -> upper-left bend -> slanted middle -> lower-right
    bend -> bottom bar. It is rotationally symmetric about the tile centre.
    """
    slant = math.radians(MIDDLE_SLANT_DEG)
    c1 = (0.0, 0.0)
    p1 = (c1[0] - BEND_RADIUS * math.sin(slant), c1[1] + BEND_RADIUS * math.cos(slant))
    p2 = (p1[0] + MIDDLE_LENGTH * math.cos(slant), p1[1] + MIDDLE_LENGTH * math.sin(slant))
    c2 = (p2[0] - BEND_RADIUS * math.sin(slant), p2[1] + BEND_RADIUS * math.cos(slant))
    top_y = c1[1] - BEND_RADIUS
    bottom_y = c2[1] + BEND_RADIUS

    raw = [
        (c1[0] + BAR_LENGTH, top_y, -1.0, 0.0),
        (c1[0], top_y, -1.0, 0.0),
    ]
    steps = 320
    a0, a1 = 270.0, 90.0 + MIDDLE_SLANT_DEG
    for i in range(1, steps + 1):
        theta = math.radians(a0 + (a1 - a0) * i / steps)
        raw.append(
            (
                c1[0] + BEND_RADIUS * math.cos(theta),
                c1[1] + BEND_RADIUS * math.sin(theta),
                math.sin(theta),
                -math.cos(theta),
            )
        )
    raw.append((p2[0], p2[1], math.cos(slant), math.sin(slant)))
    b0 = MIDDLE_SLANT_DEG - 90.0
    for i in range(1, steps + 1):
        theta = math.radians(b0 + (90.0 - b0) * i / steps)
        raw.append(
            (
                c2[0] + BEND_RADIUS * math.cos(theta),
                c2[1] + BEND_RADIUS * math.sin(theta),
                -math.sin(theta),
                math.cos(theta),
            )
        )
    raw.append((c2[0] - BAR_LENGTH, bottom_y, -1.0, 0.0))

    samples = []
    length = 0.0
    prev = None
    for x, y, tx, ty in raw:
        tangent = math.hypot(tx, ty) or 1.0
        tx, ty = tx / tangent, ty / tangent
        if prev is not None:
            length += math.hypot(x - prev[0], y - prev[1])
        samples.append((x, y, tx, ty, length))
        prev = (x, y)
    total = length

    xs = [sample[0] for sample in samples]
    ys = [sample[1] for sample in samples]
    half = RIBBON_WIDTH / 2
    offset_x = BASE / 2 - (min(xs) - half + max(xs) + half) / 2
    offset_y = BASE / 2 - (min(ys) - half + max(ys) + half) / 2
    samples = [
        (x + offset_x, y + offset_y, tx, ty, s)
        for x, y, tx, ty, s in samples
    ]
    return samples, total


def at_s(samples, total: float, s: float):
    s = max(0.0, min(total, s))
    lo, hi = 0, len(samples) - 1
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if samples[mid][4] <= s:
            lo = mid
        else:
            hi = mid
    x0, y0, tx0, ty0, s0 = samples[lo]
    x1, y1, tx1, ty1, s1 = samples[hi]
    f = 0.0 if s1 == s0 else (s - s0) / (s1 - s0)
    return (
        x0 + (x1 - x0) * f,
        y0 + (y1 - y0) * f,
        tx0 + (tx1 - tx0) * f,
        ty0 + (ty1 - ty0) * f,
    )


def cross_section(samples, total: float, s: float, slant: float = 0.0):
    x, y, tx, ty = at_s(samples, total, s)
    tangent = math.hypot(tx, ty) or 1.0
    tx, ty = tx / tangent, ty / tangent
    nx, ny = -ty, tx
    half = RIBBON_WIDTH / 2
    a = (x + nx * half + tx * slant, y + ny * half + ty * slant)
    b = (x - nx * half - tx * slant, y - ny * half - ty * slant)
    return a, b, (tx, ty)


def ribbon_polygon(
    samples,
    total: float,
    s0: float,
    s1: float,
    start_cut: float = 0.0,
    end_cut: float = 0.0,
) -> list[tuple[int, int]]:
    """Closed ribbon slice between arclength s0 and s1 (1024-space -> px)."""
    half = RIBBON_WIDTH / 2
    left: list[tuple[float, float]] = []
    right: list[tuple[float, float]] = []

    x, y, tx, ty = at_s(samples, total, s0)
    tangent = math.hypot(tx, ty) or 1.0
    tx, ty = tx / tangent, ty / tangent
    nx, ny = -ty, tx
    left.append((x + nx * half + tx * start_cut, y + ny * half + ty * start_cut))
    right.append((x - nx * half - tx * start_cut, y - ny * half - ty * start_cut))

    for sample in samples:
        if s0 < sample[4] < s1:
            x, y, tx, ty, _ = sample
            nx, ny = -ty, tx
            left.append((x + nx * half, y + ny * half))
            right.append((x - nx * half, y - ny * half))

    x, y, tx, ty = at_s(samples, total, s1)
    tangent = math.hypot(tx, ty) or 1.0
    tx, ty = tx / tangent, ty / tangent
    nx, ny = -ty, tx
    left.append((x + nx * half + tx * end_cut, y + ny * half + ty * end_cut))
    right.append((x - nx * half - tx * end_cut, y - ny * half - ty * end_cut))

    points = left + right[::-1]
    return [(px(x), px(y)) for x, y in points]


def vertical_color(top, bottom, y0: float = 0.0, y1: float = 1.0) -> Image.Image:
    gradient = Image.new("RGB", (1, CANVAS))
    access = gradient.load()
    for y in range(CANVAS):
        t = max(0.0, min(1.0, (y / (CANVAS - 1) - y0) / (y1 - y0)))
        access[0, y] = tuple(
            int(round(top[i] + (bottom[i] - top[i]) * t)) for i in range(3)
        )
    return gradient.resize((CANVAS, CANVAS), Image.Resampling.BILINEAR).convert("RGBA")


def alpha_gradient(peak: int, start: float, end: float) -> Image.Image:
    """Vertical alpha ramp from `peak` at `start` to 0 at `end`."""
    column = Image.new("L", (1, CANVAS))
    access = column.load()
    lo, hi = (start, end) if start < end else (end, start)
    for y in range(CANVAS):
        t = y / (CANVAS - 1)
        if lo <= t <= hi:
            span = (t - start) / (end - start)
            value = peak * (max(0.0, 1.0 - span) ** 1.5)
        else:
            value = 0.0
        access[0, y] = int(round(value))
    return column.resize((CANVAS, CANVAS), Image.Resampling.BILINEAR)


def build_tile() -> tuple[Image.Image, Image.Image]:
    """Persimmon squircle with subtle sheen, shade and rim highlight."""
    img = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    mask = Image.new("L", (CANVAS, CANVAS), 0)
    ImageDraw.Draw(mask).polygon(squircle_polygon(), fill=255)
    img.paste(vertical_color(TILE_TOP, TILE_BOTTOM), (0, 0), mask)

    # Soft top sheen.
    sheen_alpha = Image.composite(
        alpha_gradient(34, 0.0, 0.36), Image.new("L", (CANVAS, CANVAS), 0), mask
    )
    sheen = Image.new("RGBA", (CANVAS, CANVAS), (255, 255, 255, 255))
    sheen.putalpha(sheen_alpha)
    img.alpha_composite(sheen)

    # Soft bottom shade.
    shade_alpha = Image.composite(
        alpha_gradient(38, 1.0, 0.62), Image.new("L", (CANVAS, CANVAS), 0), mask
    )
    shade = Image.new("RGBA", (CANVAS, CANVAS), (120, 30, 8, 255))
    shade.putalpha(shade_alpha)
    img.alpha_composite(shade)

    # Inner rim highlight following the squircle.
    rim = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    draw_rim = ImageDraw.Draw(rim)
    inset = px(8)
    center = px(BASE / 2)
    scale = 1.0 - 2.0 * inset / CANVAS
    outline = [
        ((x - center) * scale + center, (y - center) * scale + center)
        for x, y in squircle_polygon()
    ]
    draw_rim.line(
        outline + [outline[0]], fill=(255, 236, 220, 46), width=px(3), joint="curve"
    )
    rim_alpha = Image.composite(
        rim.split()[3], Image.new("L", (CANVAS, CANVAS), 0), mask
    )
    rim.putalpha(rim_alpha)
    img.alpha_composite(rim)
    return img, mask


def render_master() -> Image.Image:
    """Render the icon at 4096x4096 (4x supersampled from 1024-space)."""
    samples, total = build_path()
    img, tile_mask = build_tile()

    ribbon_mask = Image.new("L", (CANVAS, CANVAS), 0)
    ImageDraw.Draw(ribbon_mask).polygon(
        ribbon_polygon(
            samples, total, 0.0, total, start_cut=END_CUT_SLANT, end_cut=-END_CUT_SLANT
        ),
        fill=255,
    )

    # Paper drop shadow: broad soft lift plus a tight contact shadow.
    for blur, strength, offset_y in ((18, 0.40, 20), (5, 0.30, 8)):
        alpha = ribbon_mask.filter(ImageFilter.GaussianBlur(px(blur))).point(
            lambda value, strength=strength: int(value * strength)
        )
        layer = Image.new("RGBA", (CANVAS, CANVAS), SHADOW + (0,))
        layer.putalpha(alpha)
        img.alpha_composite(layer, (0, px(offset_y)))

    # Clip shadow bleed to the tile so the corners stay transparent.
    red, green, blue, alpha = img.split()
    alpha = Image.composite(alpha, Image.new("L", (CANVAS, CANVAS), 0), tile_mask)
    img = Image.merge("RGBA", (red, green, blue, alpha))

    # Warm peach fold: the ribbon's reverse side across the waist.
    s0 = FOLD_START * total
    s1 = FOLD_END * total
    slant = FOLD_CREASE_SLANT
    peach_mask = Image.new("L", (CANVAS, CANVAS), 0)
    ImageDraw.Draw(peach_mask).polygon(
        ribbon_polygon(samples, total, s0, s1, start_cut=slant, end_cut=-slant),
        fill=255,
    )
    ivory_mask = Image.composite(
        Image.new("L", (CANVAS, CANVAS), 0), ribbon_mask, peach_mask
    )

    # Soft shadow cast by the folded layer onto the ivory beyond each crease.
    for s, direction, crease_slant in ((s0, -1.0, slant), (s1, 1.0, -slant)):
        a_pt, b_pt, (tx, ty) = cross_section(samples, total, s, crease_slant)
        dx, dy = tx * direction * 7.0, ty * direction * 7.0
        line_mask = Image.new("L", (CANVAS, CANVAS), 0)
        ImageDraw.Draw(line_mask).line(
            [
                (px(a_pt[0] + dx), px(a_pt[1] + dy)),
                (px(b_pt[0] + dx), px(b_pt[1] + dy)),
            ],
            fill=255,
            width=px(12),
        )
        line_mask = line_mask.filter(ImageFilter.GaussianBlur(px(7)))
        line_mask = Image.composite(
            line_mask, Image.new("L", (CANVAS, CANVAS), 0), ivory_mask
        )
        layer = Image.new("RGBA", (CANVAS, CANVAS), CREASE + (0,))
        layer.putalpha(line_mask.point(lambda value: int(value * 0.34)))
        img.alpha_composite(layer)

    # Ivory ribbon and peach fold fills (soft vertical shading).
    ivory = vertical_color(IVORY_LIGHT, IVORY_DEEP, 0.14, 0.88)
    ivory.putalpha(ivory_mask)
    img.alpha_composite(ivory)
    peach = vertical_color(PEACH_LIGHT, PEACH_DEEP, 0.28, 0.78)
    peach.putalpha(peach_mask)
    img.alpha_composite(peach)

    # Fold creases: a warm edge highlight on the peach side and a crisp line.
    for s, direction, crease_slant in ((s0, -1.0, slant), (s1, 1.0, -slant)):
        a_pt, b_pt, (tx, ty) = cross_section(samples, total, s, crease_slant)
        dx, dy = tx * -direction * 5.0, ty * -direction * 5.0
        highlight_mask = Image.new("L", (CANVAS, CANVAS), 0)
        ImageDraw.Draw(highlight_mask).line(
            [
                (px(a_pt[0] + dx), px(a_pt[1] + dy)),
                (px(b_pt[0] + dx), px(b_pt[1] + dy)),
            ],
            fill=255,
            width=px(5),
        )
        highlight_mask = Image.composite(
            highlight_mask, Image.new("L", (CANVAS, CANVAS), 0), peach_mask
        )
        highlight = Image.new("RGBA", (CANVAS, CANVAS), HIGHLIGHT + (0,))
        highlight.putalpha(highlight_mask.point(lambda value: int(value * 0.55)))
        img.alpha_composite(highlight)

        crease_mask = Image.new("L", (CANVAS, CANVAS), 0)
        ImageDraw.Draw(crease_mask).line(
            [(px(a_pt[0]), px(a_pt[1])), (px(b_pt[0]), px(b_pt[1]))],
            fill=255,
            width=px(3),
        )
        crease_mask = Image.composite(
            crease_mask, Image.new("L", (CANVAS, CANVAS), 0), ribbon_mask
        )
        crease = Image.new("RGBA", (CANVAS, CANVAS), CREASE + (0,))
        crease.putalpha(crease_mask.point(lambda value: int(value * 0.62)))
        img.alpha_composite(crease)

    return img


def downsample(master: Image.Image, size: int) -> Image.Image:
    return master.resize((size, size), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# ICNS container (PNG-backed chunks), written manually so it works everywhere.
# ---------------------------------------------------------------------------

ICNS_CHUNKS = [
    ("icp4", 16),   # 16x16
    ("icp5", 32),   # 32x32
    ("icp6", 64),   # 64x64
    ("ic07", 128),  # 128x128
    ("ic08", 256),  # 256x256
    ("ic09", 512),  # 512x512
    ("ic10", 1024), # 512x512@2x
    ("ic11", 32),   # 16x16@2x
    ("ic12", 64),   # 32x32@2x
    ("ic13", 256),  # 128x128@2x
    ("ic14", 512),  # 256x256@2x
]


def png_bytes(image: Image.Image) -> bytes:
    from io import BytesIO

    buffer = BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def write_icns(path: Path, images: dict[int, Image.Image]) -> None:
    chunks = []
    for chunk_type, size in ICNS_CHUNKS:
        payload = png_bytes(images[size])
        chunks.append(chunk_type.encode("ascii") + struct.pack(">I", len(payload) + 8) + payload)
    body = b"".join(chunks)
    path.write_bytes(b"icns" + struct.pack(">I", len(body) + 8) + body)


def dib_payload(image: Image.Image) -> bytes:
    """32-bit bottom-up DIB (XOR bitmap + 1-bit AND mask) for an ICO entry."""
    width, height = image.size
    pixels = image.convert("RGBA").load()

    xor_bitmap = bytearray()
    for y in range(height - 1, -1, -1):
        for x in range(width):
            red, green, blue, alpha = pixels[x, y]
            xor_bitmap += bytes((blue, green, red, alpha))

    mask_stride = ((width + 31) // 32) * 4
    and_mask = bytearray(mask_stride * height)
    for y in range(height):
        row_start = (height - 1 - y) * mask_stride
        for x in range(width):
            if pixels[x, y][3] == 0:
                and_mask[row_start + (x >> 3)] |= 0x80 >> (x & 7)

    header = struct.pack(
        "<IiiHHIIiiII",
        40,                          # biSize
        width,                       # biWidth
        height * 2,                  # biHeight (XOR + AND)
        1,                           # biPlanes
        32,                          # biBitCount
        0,                           # biCompression (BI_RGB)
        len(xor_bitmap) + len(and_mask),  # biSizeImage
        0, 0, 0, 0,
    )
    return header + bytes(xor_bitmap) + bytes(and_mask)


def write_ico(path: Path, images: dict[int, Image.Image]) -> None:
    """Write an ICO with 32-bit DIB entries for <=128px and PNG for 256px."""
    entries = []
    for size in ICO_SIZES:
        payload = png_bytes(images[size]) if size >= 256 else dib_payload(images[size])
        entries.append((size, payload))

    offset = 6 + 16 * len(entries)
    header = bytearray(struct.pack("<HHH", 0, 1, len(entries)))
    for size, payload in entries:
        dimension = size if size < 256 else 0
        header += struct.pack(
            "<BBBBHHII", dimension, dimension, 0, 0, 1, 32, len(payload), offset
        )
        offset += len(payload)
    path.write_bytes(bytes(header) + b"".join(payload for _, payload in entries))


def parse_icns(path: Path) -> list[tuple[str, int, bool, bytes]]:
    data = path.read_bytes()
    if len(data) < 8 or data[:4] != b"icns":
        raise ValueError("not an ICNS container")
    declared = struct.unpack(">I", data[4:8])[0]
    if declared != len(data):
        raise ValueError(f"ICNS length mismatch: header {declared}, file {len(data)}")
    offset = 8
    result = []
    while offset < len(data):
        if offset + 8 > len(data):
            raise ValueError("truncated ICNS chunk header")
        chunk_type = data[offset : offset + 4].decode("ascii")
        chunk_length = struct.unpack(">I", data[offset + 4 : offset + 8])[0]
        if chunk_length < 8 or offset + chunk_length > len(data):
            raise ValueError(f"invalid ICNS chunk length for {chunk_type}")
        payload = data[offset + 8 : offset + chunk_length]
        result.append((chunk_type, chunk_length - 8, payload[:8] == b"\x89PNG\r\n\x1a\n", payload))
        offset += chunk_length
    return result


# ---------------------------------------------------------------------------
# Output + verification
# ---------------------------------------------------------------------------


def write_outputs(master: Image.Image) -> dict[int, Image.Image]:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    images = {size: downsample(master, size) for size in sorted(set(SIZES + ICO_SIZES))}

    for size in SIZES:
        images[size].save(OUT_DIR / f"seemd-{size}.png", format="PNG", optimize=True)

    # Classic 32-bit DIB frames for small sizes, PNG for 256px.
    write_ico(OUT_DIR / "seemd.ico", images)

    write_icns(OUT_DIR / "seemd.icns", images)

    # 256px master copy for Linux hicolor theme installation.
    images[256].save(OUT_DIR / "seemd.png", format="PNG", optimize=True)
    return images


def verify_png_shape(image: Image.Image, label: str, errors: list[str]) -> None:
    """Check transparent corners and an opaque centre on a generated image."""
    rgba = image.convert("RGBA")
    width, height = rgba.size
    for x, y in ((0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1)):
        if rgba.getpixel((x, y))[3] != 0:
            errors.append(f"{label}: corner ({x},{y}) is not transparent")
    if rgba.getpixel((width // 2, height // 2))[3] != 255:
        errors.append(f"{label}: centre pixel is not opaque")


def verify_outputs() -> list[str]:
    report: list[str] = []
    errors: list[str] = []

    for size in SIZES:
        path = OUT_DIR / f"seemd-{size}.png"
        if not path.is_file():
            errors.append(f"missing {path.name}")
            continue
        with Image.open(path) as image:
            image.load()
            if image.size != (size, size):
                errors.append(f"{path.name}: expected {size}x{size}, got {image.size}")
            if image.mode != "RGBA":
                errors.append(f"{path.name}: expected RGBA, got {image.mode}")
            if path.stat().st_size < 200:
                errors.append(f"{path.name}: suspiciously small ({path.stat().st_size} bytes)")
            verify_png_shape(image, path.name, errors)
            report.append(f"  {path.name:<16} {image.size[0]:>4}x{image.size[1]:<4} {image.mode} {path.stat().st_size:>7} bytes")

    ico_path = OUT_DIR / "seemd.ico"
    if not ico_path.is_file():
        errors.append("missing seemd.ico")
    else:
        with Image.open(ico_path) as ico:
            sizes = sorted(ico.ico.sizes())
            expected = [(size, size) for size in ICO_SIZES]
            if sizes != expected:
                errors.append(f"seemd.ico: expected frames {expected}, got {sizes}")
            for size in ICO_SIZES:
                ico.size = (size, size)
                ico.load()
                if ico.size != (size, size):
                    errors.append(f"seemd.ico: frame {size} failed to load")
                    continue
                frame = ico.convert("RGBA")
                with Image.open(OUT_DIR / f"seemd-{size}.png") as png_file:
                    reference = png_file.convert("RGBA")
                if frame.size != reference.size or frame.tobytes() != reference.tobytes():
                    errors.append(f"seemd.ico: frame {size} pixels differ from seemd-{size}.png")
            report.append(f"  seemd.ico        frames={sizes} {ico_path.stat().st_size} bytes")

    icns_path = OUT_DIR / "seemd.icns"
    if not icns_path.is_file():
        errors.append("missing seemd.icns")
    else:
        try:
            chunks = parse_icns(icns_path)
            types = [chunk[0] for chunk in chunks]
            for required in ("ic07", "ic08", "ic09", "ic10", "ic11", "ic12", "ic13", "ic14"):
                if required not in types:
                    errors.append(f"seemd.icns: missing {required} chunk")
            for chunk_type, _, is_png, payload in chunks:
                if not is_png:
                    errors.append(f"seemd.icns: {chunk_type} payload is not PNG")
            expected_sizes = dict(ICNS_CHUNKS)
            for chunk_type, _, is_png, payload in chunks:
                if not is_png:
                    continue
                from io import BytesIO

                with Image.open(BytesIO(payload)) as chunk_image:
                    chunk_image.load()
                    wanted = expected_sizes.get(chunk_type)
                    if wanted is not None and chunk_image.size != (wanted, wanted):
                        errors.append(
                            f"seemd.icns: {chunk_type} expected {wanted}x{wanted}, got {chunk_image.size}"
                        )
                    if chunk_image.mode != "RGBA":
                        errors.append(
                            f"seemd.icns: {chunk_type} expected RGBA, got {chunk_image.mode}"
                        )
            report.append(f"  seemd.icns       chunks={','.join(types)} {icns_path.stat().st_size} bytes")
        except ValueError as exc:
            errors.append(f"seemd.icns: {exc}")
        try:
            with Image.open(icns_path) as icns:
                icns.load()
                report.append(f"  seemd.icns (Pillow open) {icns.size[0]}x{icns.size[1]} {icns.mode}")
        except Exception as exc:  # pragma: no cover - diagnostic path
            errors.append(f"seemd.icns: Pillow could not open it: {exc}")

    px256 = OUT_DIR / "seemd.png"
    if not px256.is_file():
        errors.append("missing seemd.png")
    else:
        with Image.open(px256) as image:
            image.load()
            if image.size != (256, 256):
                errors.append(f"seemd.png: expected 256x256, got {image.size}")
            verify_png_shape(image, "seemd.png", errors)
            report.append(f"  seemd.png        {image.size[0]:>4}x{image.size[1]:<4} {image.mode} {px256.stat().st_size:>7} bytes")

    if errors:
        raise SystemExit("Icon verification failed:\n  " + "\n  ".join(errors))
    return report


def main() -> int:
    master = render_master()
    write_outputs(master)
    report = verify_outputs()
    print(f"Generated Seemd icons in {OUT_DIR}")
    print("\n".join(report))
    return 0


if __name__ == "__main__":
    sys.exit(main())
