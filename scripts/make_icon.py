"""Generates assets/app.ico and assets/app.png for Theme Switcher.

Pure standard library so it runs anywhere Python 3 does. The icon is an amber sun on a rounded
navy tile, matching the sun tray icon drawn by src/icons.rs. Re-run after changing the design:

    python scripts/make_icon.py
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"

ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
SUPERSAMPLE = 4

DESIGN = 256.0
TILE_MARGIN = 8.0
TILE_RADIUS = 58.0
BG_TOP = (40, 54, 82)
BG_BOTTOM = (17, 23, 36)
SUN_FILL = (247, 174, 60)
SUN_OUTLINE = (196, 118, 16)
SUN_CENTER = (128.0, 128.0)
SUN_DISC_RADIUS = 43.0
SUN_OUTLINE_WIDTH = 7.0
SUN_RAY_START = 66.0
SUN_RAY_END = 99.0
SUN_RAY_HALF_WIDTH = 11.0


def distance(x: float, y: float, cx: float, cy: float) -> float:
    return math.hypot(x - cx, y - cy)


def distance_to_segment(x: float, y: float, ax: float, ay: float, bx: float, by: float) -> float:
    vx, vy = bx - ax, by - ay
    wx, wy = x - ax, y - ay
    length_sq = vx * vx + vy * vy
    t = 0.0 if length_sq == 0.0 else max(0.0, min(1.0, (wx * vx + wy * vy) / length_sq))
    return distance(x, y, ax + vx * t, ay + vy * t)


def rounded_square_sdf(x: float, y: float) -> float:
    half = DESIGN / 2.0 - TILE_MARGIN
    qx = abs(x - DESIGN / 2.0) - (half - TILE_RADIUS)
    qy = abs(y - DESIGN / 2.0) - (half - TILE_RADIUS)
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    inside = min(max(qx, qy), 0.0)
    return outside + inside - TILE_RADIUS


def blend(a: tuple[int, int, int], b: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return (
        round(a[0] + (b[0] - a[0]) * t),
        round(a[1] + (b[1] - a[1]) * t),
        round(a[2] + (b[2] - a[2]) * t),
    )


def sample(u: float, v: float) -> tuple[int, int, int] | None:
    """Colour at design position (u, v) in [0, 1], or None outside the rounded tile."""
    x, y = u * DESIGN, v * DESIGN
    if rounded_square_sdf(x, y) > 0.0:
        return None
    disc = distance(x, y, *SUN_CENTER) - SUN_DISC_RADIUS
    if disc <= 0.0:
        return SUN_OUTLINE if disc > -SUN_OUTLINE_WIDTH else SUN_FILL
    for ray in range(8):
        angle = math.pi / 4.0 * ray
        dx, dy = math.cos(angle), math.sin(angle)
        ax, ay = SUN_CENTER[0] + dx * SUN_RAY_START, SUN_CENTER[1] + dy * SUN_RAY_START
        bx, by = SUN_CENTER[0] + dx * SUN_RAY_END, SUN_CENTER[1] + dy * SUN_RAY_END
        if distance_to_segment(x, y, ax, ay, bx, by) <= SUN_RAY_HALF_WIDTH:
            return SUN_FILL
    # Background gradient, slightly lighter toward the top.
    t = max(0.0, min(1.0, (v - TILE_MARGIN / DESIGN) / (1.0 - 2.0 * TILE_MARGIN / DESIGN)))
    return blend(BG_TOP, BG_BOTTOM, t)


def render(size: int) -> bytes:
    """Straight-alpha RGBA pixels for one icon size."""
    out = bytearray()
    samples = SUPERSAMPLE * SUPERSAMPLE
    step = 1.0 / SUPERSAMPLE
    for y in range(size):
        for x in range(size):
            red = green = blue = covered = 0
            for sy in range(SUPERSAMPLE):
                for sx in range(SUPERSAMPLE):
                    u = (x + (sx + 0.5) * step) / size
                    v = (y + (sy + 0.5) * step) / size
                    color = sample(u, v)
                    if color is not None:
                        red += color[0]
                        green += color[1]
                        blue += color[2]
                        covered += 1
            if covered == 0:
                out += b"\x00\x00\x00\x00"
            else:
                out += bytes(
                    (
                        red // covered,
                        green // covered,
                        blue // covered,
                        (covered * 255 + samples // 2) // samples,
                    )
                )
    return bytes(out)


def png(size: int, rgba: bytes) -> bytes:
    stride = size * 4
    raw = b"".join(b"\x00" + rgba[y * stride : (y + 1) * stride] for y in range(size))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def build() -> None:
    ASSETS.mkdir(exist_ok=True)
    images = [png(size, render(size)) for size in ICO_SIZES]
    header = struct.pack("<HHH", 0, 1, len(ICO_SIZES))
    offset = 6 + 16 * len(ICO_SIZES)
    entries = bytearray()
    for size, data in zip(ICO_SIZES, images):
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    (ASSETS / "app.ico").write_bytes(header + bytes(entries) + b"".join(images))
    (ASSETS / "app.png").write_bytes(images[ICO_SIZES.index(256)])
    print(f"wrote {ASSETS / 'app.ico'} ({len(ICO_SIZES)} sizes) and {ASSETS / 'app.png'}")


if __name__ == "__main__":
    build()
