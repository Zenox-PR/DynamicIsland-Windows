"""Draws the application icon (original artwork) into crates/island-app/assets.

Standard library only: rounded shapes are computed from their distance to each pixel.
"""
import struct
import zlib
from pathlib import Path

TOP, BOTTOM = (94, 92, 230), (32, 30, 78)


def rounded(x, y, left, top, right, bottom, radius):
    """Signed distance to a rounded rectangle, negative inside."""
    dx = abs(x - (left + right) / 2) - ((right - left) / 2 - radius)
    dy = abs(y - (top + bottom) / 2) - ((bottom - top) / 2 - radius)
    outside = (max(dx, 0) ** 2 + max(dy, 0) ** 2) ** 0.5
    return outside + min(max(dx, dy), 0) - radius


def pixels(size):
    """Rows of RGBA on a 1024-unit canvas, antialiased over one output pixel."""
    unit = 1024 / size
    cover = lambda distance: min(1.0, max(0.0, 0.5 - distance / unit))
    rows = []
    for row in range(size):
        y = (row + 0.5) * unit
        t = y / 1024
        line = []
        for column in range(size):
            x = (column + 0.5) * unit
            colour = [a + (b - a) * t for a, b in zip(TOP, BOTTOM)]
            alpha = cover(rounded(x, y, 40, 40, 984, 984, 228))
            for distance, paint in (
                (rounded(x, y, 112, 332, 912, 652, 160), (0, 0, 0)),
                (rounded(x, y, 196, 416, 348, 568, 48), (255, 110, 130)),
                (rounded(x, y, 640, 448, 700, 536, 30), (48, 209, 88)),
                (rounded(x, y, 728, 404, 788, 580, 30), (48, 209, 88)),
                (rounded(x, y, 816, 440, 876, 544, 30), (48, 209, 88)),
            ):
                k = cover(distance)
                colour = [c + (p - c) * k for c, p in zip(colour, paint)]
            line.append((*(round(c) for c in colour), round(alpha * 255)))
        rows.append(line)
    return rows


def png(size):
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    raw = b"".join(b"\0" + bytes(v for p in line for v in p) for line in pixels(size))
    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def bitmap(size):
    """The classic icon entry: bottom-up BGRA followed by an empty 1-bit mask."""
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    colour = b"".join(bytes((b, g, r, a)) for line in reversed(pixels(size)) for r, g, b, a in line)
    mask = bytes((size + 31) // 32 * 4 * size)
    return header + colour + mask


def main():
    out = Path(__file__).resolve().parent.parent / "crates" / "island-app" / "assets"
    out.mkdir(parents=True, exist_ok=True)
    images = [(s, bitmap(s)) for s in (16, 20, 24, 32, 40, 48, 64)] + [(256, png(256))]
    offset = 6 + 16 * len(images)
    directory, body = struct.pack("<HHH", 0, 1, len(images)), b""
    for size, data in images:
        directory += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
        body += data
    (out / "dynamic-island.ico").write_bytes(directory + body)
    (out / "dynamic-island.png").write_bytes(png(256))


if __name__ == "__main__":
    main()
