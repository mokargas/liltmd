#!/usr/bin/env python3
"""Generate the LiltMD icon set.

Deterministic, dependency-light (Pillow only) generator for every icon asset
shipped by the LiltMD desktop app:

    assets/icons/liltmd-{16,24,32,48,64,128,256,512,1024}.png
    assets/icons/liltmd.ico    (16, 24, 32, 48, 64, 128, 256)
    assets/icons/liltmd.icns   (ic07..ic14 plus icp4..icp6, PNG chunks)
    assets/icons/liltmd.png    (256x256 copy used by Linux packaging)

Design: a sage green squircle tile with transparent corners holding a single
folded paper L. The ivory downstroke turns into a rising swash, exposing
the mint underside at the bend. Draw at 4x and downsample with LANCZOS.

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

# Sage tile.
TILE_TOP = (108, 179, 141)
TILE_BOTTOM = (52, 110, 80)
TILE_EXPONENT = 3.8

# Paper ribbon.
IVORY_LIGHT = (255, 250, 242)
IVORY_DEEP = (252, 251, 248)
MINT_LIGHT = (190, 234, 208)
MINT_DEEP = (124, 189, 153)
SHADOW = (8, 21, 14)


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
    """Sage squircle with subtle sheen, shade and rim highlight."""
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
    shade = Image.new("RGBA", (CANVAS, CANVAS), (*SHADOW, 255))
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
        outline + [outline[0]], fill=(*IVORY_LIGHT, 46), width=px(3), joint="curve"
    )
    rim_alpha = Image.composite(
        rim.split()[3], Image.new("L", (CANVAS, CANVAS), 0), mask
    )
    rim.putalpha(rim_alpha)
    img.alpha_composite(rim)
    return img, mask


def render_master() -> Image.Image:
    img, _ = build_tile()

    def curve(a, b, c, d):
        for i in range(129):
            t = i / 128
            u = 1 - t
            yield tuple(
                px(u**3 * w + 3 * u*u*t * x + 3 * u*t*t * y + t**3 * z)
                for w, x, y, z in zip(a, b, c, d)
            )

    # The foot curls up at the right, with a straight cut across the tip.
    upper = list(curve((430, 590), (540, 590), (650, 590), (770, 462)))
    lower = list(curve((838, 638), (748, 746), (610, 798), (446, 798)))
    turn = list(curve((446, 798), (304, 798), (248, 745), (248, 650)))
    stem = [(px(304), px(188)), (px(488), px(146))]
    mask = Image.new("L", img.size)
    ImageDraw.Draw(mask).polygon(stem + upper + lower + turn, fill=255)
    shadow = mask.filter(ImageFilter.GaussianBlur(px(18))).point(lambda a: a * 0.38)
    img.paste(SHADOW, (0, px(16), CANVAS, CANVAS + px(16)), shadow)
    img.paste(vertical_color(IVORY_LIGHT, IVORY_DEEP), mask=mask)

    fold = Image.new("L", img.size)
    ImageDraw.Draw(fold).polygon([upper[0], *turn], fill=255)
    img.paste(vertical_color(MINT_DEEP, MINT_LIGHT, 0.58, 0.78), mask=fold)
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
        images[size].save(OUT_DIR / f"liltmd-{size}.png", format="PNG", optimize=True)

    # Classic 32-bit DIB frames for small sizes, PNG for 256px.
    write_ico(OUT_DIR / "liltmd.ico", images)

    write_icns(OUT_DIR / "liltmd.icns", images)

    # 256px master copy for Linux hicolor theme installation.
    images[256].save(OUT_DIR / "liltmd.png", format="PNG", optimize=True)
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
        path = OUT_DIR / f"liltmd-{size}.png"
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

    ico_path = OUT_DIR / "liltmd.ico"
    if not ico_path.is_file():
        errors.append("missing liltmd.ico")
    else:
        with Image.open(ico_path) as ico:
            sizes = sorted(ico.ico.sizes())
            expected = [(size, size) for size in ICO_SIZES]
            if sizes != expected:
                errors.append(f"liltmd.ico: expected frames {expected}, got {sizes}")
            for size in ICO_SIZES:
                ico.size = (size, size)
                ico.load()
                if ico.size != (size, size):
                    errors.append(f"liltmd.ico: frame {size} failed to load")
                    continue
                frame = ico.convert("RGBA")
                with Image.open(OUT_DIR / f"liltmd-{size}.png") as png_file:
                    reference = png_file.convert("RGBA")
                if frame.size != reference.size or frame.tobytes() != reference.tobytes():
                    errors.append(f"liltmd.ico: frame {size} pixels differ from liltmd-{size}.png")
            report.append(f"  liltmd.ico        frames={sizes} {ico_path.stat().st_size} bytes")

    icns_path = OUT_DIR / "liltmd.icns"
    if not icns_path.is_file():
        errors.append("missing liltmd.icns")
    else:
        try:
            chunks = parse_icns(icns_path)
            types = [chunk[0] for chunk in chunks]
            for required in ("ic07", "ic08", "ic09", "ic10", "ic11", "ic12", "ic13", "ic14"):
                if required not in types:
                    errors.append(f"liltmd.icns: missing {required} chunk")
            for chunk_type, _, is_png, payload in chunks:
                if not is_png:
                    errors.append(f"liltmd.icns: {chunk_type} payload is not PNG")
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
                            f"liltmd.icns: {chunk_type} expected {wanted}x{wanted}, got {chunk_image.size}"
                        )
                    if chunk_image.mode != "RGBA":
                        errors.append(
                            f"liltmd.icns: {chunk_type} expected RGBA, got {chunk_image.mode}"
                        )
            report.append(f"  liltmd.icns       chunks={','.join(types)} {icns_path.stat().st_size} bytes")
        except ValueError as exc:
            errors.append(f"liltmd.icns: {exc}")
        try:
            with Image.open(icns_path) as icns:
                icns.load()
                report.append(f"  liltmd.icns (Pillow open) {icns.size[0]}x{icns.size[1]} {icns.mode}")
        except Exception as exc:  # pragma: no cover - diagnostic path
            errors.append(f"liltmd.icns: Pillow could not open it: {exc}")

    px256 = OUT_DIR / "liltmd.png"
    if not px256.is_file():
        errors.append("missing liltmd.png")
    else:
        with Image.open(px256) as image:
            image.load()
            if image.size != (256, 256):
                errors.append(f"liltmd.png: expected 256x256, got {image.size}")
            verify_png_shape(image, "liltmd.png", errors)
            report.append(f"  liltmd.png        {image.size[0]:>4}x{image.size[1]:<4} {image.mode} {px256.stat().st_size:>7} bytes")

    if errors:
        raise SystemExit("Icon verification failed:\n  " + "\n  ".join(errors))
    return report


def main() -> int:
    master = render_master()
    write_outputs(master)
    report = verify_outputs()
    print(f"Generated LiltMD icons in {OUT_DIR}")
    print("\n".join(report))
    return 0


if __name__ == "__main__":
    sys.exit(main())
