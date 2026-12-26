#!/usr/bin/env python3
"""Generate the Seemd icon set.

Deterministic, dependency-light (Pillow only) generator for every icon asset
shipped by the Seemd desktop app:

    assets/icons/seemd-{16,24,32,48,64,128,256,512,1024}.png
    assets/icons/seemd.ico    (16, 24, 32, 48, 64, 128, 256)
    assets/icons/seemd.icns   (ic07..ic14 plus icp4..icp6, PNG chunks)
    assets/icons/seemd.png    (256x256 copy used by Linux packaging)

Design: a warm-paper rounded tile (#FBFAF7) holding a white sheet of paper
with a folded top-right corner. The sheet carries a calligraphic, quill-like
"S" monogram in ink (#2B2926) and a restrained persimmon (#C2603C) underline
accent. Everything is drawn at 4x supersampling and downsampled with LANCZOS.

Usage:
    python scripts/make_icon.py
"""

from __future__ import annotations

import math
import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "assets" / "icons"

BASE = 1024
SUPERSAMPLE = 4
CANVAS = BASE * SUPERSAMPLE

SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]

PAPER = (251, 250, 247)  # #FBFAF7 warm paper
WHITE = (255, 255, 255)
INK = (43, 41, 38)  # #2B2926
ACCENT = (194, 96, 60)  # #C2603C persimmon
SHADOW = (228, 219, 204)
FOLD_FILL = (238, 231, 219)
FOLD_EDGE = (214, 203, 184)
FOLD_CREASE = (196, 184, 164)
RIM = (43, 41, 38, 24)

# Page geometry in 1024-space.
PAGE_X0, PAGE_Y0, PAGE_X1, PAGE_Y1 = 222, 180, 802, 844
PAGE_RADIUS = 46
FOLD = 172
SHADOW_OFFSET = (16, 18)

# The "S" is a variable-width ribbon along three cubic Bezier segments.
# Each segment is (p0, c1, c2, p3).
S_SEGMENTS = [
    ((644, 408), (612, 342), (414, 328), (394, 444)),
    ((394, 444), (378, 524), (650, 500), (634, 590)),
    ((634, 590), (616, 678), (414, 694), (382, 620)),
]
S_WIDTH_MIN = 66.0
S_WIDTH_MAX = 108.0

# Persimmon accent: a rounded underline bar with a terminal dot.
UNDERLINE = (346, 752, 586, 812)  # x0, y0, x1, y1
UNDERLINE_RADIUS = 30
DOT_CENTER = (648, 782)
DOT_RADIUS = 32


def px(value: float) -> int:
    return int(round(value * SUPERSAMPLE))


def cubic_point(p0, c1, c2, p3, t):
    mt = 1.0 - t
    a = mt * mt * mt
    b = 3.0 * mt * mt * t
    c = 3.0 * mt * t * t
    d = t * t * t
    return (
        a * p0[0] + b * c1[0] + c * c2[0] + d * p3[0],
        a * p0[1] + b * c1[1] + c * c2[1] + d * p3[1],
    )


def cubic_tangent(p0, c1, c2, p3, t):
    mt = 1.0 - t
    x = 3.0 * mt * mt * (c1[0] - p0[0]) + 6.0 * mt * t * (c2[0] - c1[0]) + 3.0 * t * t * (p3[0] - c2[0])
    y = 3.0 * mt * mt * (c1[1] - p0[1]) + 6.0 * mt * t * (c2[1] - c1[1]) + 3.0 * t * t * (p3[1] - c2[1])
    return x, y


def sample_spine(steps_per_segment: int = 220):
    points = []
    tangents = []
    for seg_index, (p0, c1, c2, p3) in enumerate(S_SEGMENTS):
        last = steps_per_segment - 1
        for step in range(steps_per_segment):
            if seg_index > 0 and step == 0:
                continue
            t = step / last
            points.append(cubic_point(p0, c1, c2, p3, t))
            tangents.append(cubic_tangent(p0, c1, c2, p3, t))
    return points, tangents


def spine_parameter(points):
    cumulative = [0.0]
    for (ax, ay), (bx, by) in zip(points, points[1:]):
        cumulative.append(cumulative[-1] + math.hypot(bx - ax, by - ay))
    total = cumulative[-1]
    return [c / total for c in cumulative]


def stroke_width(u: float) -> float:
    profile = math.sin(math.pi * u)
    profile = max(0.0, profile) ** 0.72
    return S_WIDTH_MIN + (S_WIDTH_MAX - S_WIDTH_MIN) * profile


def draw_monogram(layer: Image.Image) -> None:
    """Paint the calligraphic S ribbon into an 8-bit coverage layer."""
    draw = ImageDraw.Draw(layer)
    points, tangents = sample_spine()
    params = spine_parameter(points)

    left_side = []
    right_side = []
    for (x, y), (tx, ty), u in zip(points, tangents, params):
        length = math.hypot(tx, ty) or 1.0
        nx, ny = -ty / length, tx / length
        half = stroke_width(u) * 0.5
        left_side.append((px(x + nx * half), px(y + ny * half)))
        right_side.append((px(x - nx * half), px(y - ny * half)))

    draw.polygon(left_side + right_side[::-1], fill=255)

    # Round caps and a round dab at every spine sample: the dabs close the
    # small self-intersection sliver on the inside of tight bends.
    for (cx, cy), u in zip(points, params):
        radius = stroke_width(u) * 0.5
        draw.ellipse(
            [px(cx - radius), px(cy - radius), px(cx + radius), px(cy + radius)],
            fill=255,
        )


def build_page_mask() -> Image.Image:
    mask = Image.new("L", (CANVAS, CANVAS), 0)
    draw = ImageDraw.Draw(mask)
    draw.rounded_rectangle(
        [px(PAGE_X0), px(PAGE_Y0), px(PAGE_X1), px(PAGE_Y1)],
        radius=px(PAGE_RADIUS),
        fill=255,
    )
    cut_x = PAGE_X1 - FOLD
    draw.polygon(
        [
            (px(cut_x), px(PAGE_Y0)),
            (px(PAGE_X1), px(PAGE_Y0)),
            (px(PAGE_X1), px(PAGE_Y0 + FOLD)),
        ],
        fill=0,
    )
    return mask


def render_master() -> Image.Image:
    """Render the icon at 4096x4096 (4x supersampled from 1024-space)."""
    img = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    # Rounded-square tile in warm paper, with a hairline ink rim.
    draw.rounded_rectangle(
        [0, 0, CANVAS - 1, CANVAS - 1], radius=px(224), fill=PAPER + (255,)
    )
    rim_inset = px(10)
    draw.rounded_rectangle(
        [rim_inset, rim_inset, CANVAS - 1 - rim_inset, CANVAS - 1 - rim_inset],
        radius=px(214),
        outline=RIM,
        width=px(6),
    )

    page_mask = build_page_mask()

    # Flat, offset paper shadow.
    shadow_mask = Image.new("L", (CANVAS, CANVAS), 0)
    shadow_mask.paste(page_mask, (px(SHADOW_OFFSET[0]), px(SHADOW_OFFSET[1])))
    img.paste(SHADOW + (255,), (0, 0, CANVAS, CANVAS), shadow_mask)
    img.paste(WHITE + (255,), (0, 0, CANVAS, CANVAS), page_mask)

    # Folded dog-ear: the original top-right corner reflects inward.
    fold_a = (PAGE_X1 - FOLD, PAGE_Y0)
    fold_b = (PAGE_X1 - FOLD, PAGE_Y0 + FOLD)
    fold_c = (PAGE_X1, PAGE_Y0 + FOLD)
    draw.polygon(
        [(px(fold_a[0]), px(fold_a[1])), (px(fold_b[0]), px(fold_b[1])), (px(fold_c[0]), px(fold_c[1]))],
        fill=FOLD_FILL + (255,),
    )
    draw.line(
        [(px(fold_a[0]), px(fold_a[1])), (px(fold_b[0]), px(fold_b[1])), (px(fold_c[0]), px(fold_c[1]))],
        fill=FOLD_EDGE + (255,),
        width=px(6),
        joint="curve",
    )
    draw.line(
        [(px(fold_a[0]), px(fold_a[1])), (px(fold_c[0]), px(fold_c[1]))],
        fill=FOLD_CREASE + (255,),
        width=px(6),
    )

    # Ink monogram.
    ink_layer = Image.new("L", (CANVAS, CANVAS), 0)
    draw_monogram(ink_layer)
    img.paste(INK + (255,), (0, 0, CANVAS, CANVAS), ink_layer)

    # Persimmon accent.
    draw.rounded_rectangle(
        [px(UNDERLINE[0]), px(UNDERLINE[1]), px(UNDERLINE[2]), px(UNDERLINE[3])],
        radius=px(UNDERLINE_RADIUS),
        fill=ACCENT + (255,),
    )
    draw.ellipse(
        [
            px(DOT_CENTER[0] - DOT_RADIUS),
            px(DOT_CENTER[1] - DOT_RADIUS),
            px(DOT_CENTER[0] + DOT_RADIUS),
            px(DOT_CENTER[1] + DOT_RADIUS),
        ],
        fill=ACCENT + (255,),
    )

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


def parse_icns(path: Path) -> list[tuple[str, int, bool]]:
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
        result.append((chunk_type, chunk_length - 8, payload[:8] == b"\x89PNG\r\n\x1a\n"))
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
            for chunk_type, _, is_png in chunks:
                if not is_png:
                    errors.append(f"seemd.icns: {chunk_type} payload is not PNG")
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
