"""Draws the Galet logo (original artwork) into the icon, installer and site files.

Standard library only: the shapes are flattened to polygons and filled row by row.
"""
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# On a 100-unit canvas. The small shape is fuller so that it reads at 16 px.
PEBBLE = "M17 52C17 39 31 33 50 33C71 33 84 40 84 51C84 62 70 69 49 69C29 69 17 63 17 52"
SMALL_PEBBLE = "M13 52C13 37 29 30 50 30C73 30 88 38 88 51C88 64 72 72 49 72C27 72 13 65 13 52"
SHINE = "M26 42C26 40 31.8 38.4 39 38.4C46.2 38.4 52 40 52 42C52 44 46.2 45.6 39 45.6C31.8 45.6 26 44 26 42"
# A square with corners of radius 23 (0.5523 is the usual circle approximation).
SQUARE = ("M23 0C23 0 77 0 77 0C89.7 0 100 10.3 100 23C100 23 100 77 100 77C100 89.7 89.7 100 77 100"
          "C77 100 23 100 23 100C10.3 100 0 89.7 0 77C0 77 0 23 0 23C0 10.3 10.3 0 23 0")


def polygon(path, steps=24):
    """The points of a path made of one move and cubic curves."""
    numbers = [float(n) for n in path.replace("M", " ").replace("C", " ").split()]
    points = list(zip(numbers[::2], numbers[1::2]))
    out, start = [], points[0]
    for i in range(1, len(points), 3):
        a, b, end = points[i : i + 3]
        for step in range(1, steps + 1):
            t = step / steps
            u = 1 - t
            out.append(tuple(u**3 * start[k] + 3 * u * u * t * a[k] + 3 * u * t * t * b[k] + t**3 * end[k] for k in (0, 1)))
        start = end
    return out


def coverage(path, size, rows_per_pixel=8):
    """How much of each pixel the shape fills, 0 to 1."""
    scale = size / 100
    points = [(x * scale, y * scale) for x, y in polygon(path)]
    edges = list(zip(points, points[1:] + points[:1]))
    filled = [[0.0] * size for _ in range(size)]
    for row in range(size):
        for sub in range(rows_per_pixel):
            y = row + (sub + 0.5) / rows_per_pixel
            crossings = sorted(x0 + (y - y0) * (x1 - x0) / (y1 - y0) for (x0, y0), (x1, y1) in edges if (y0 <= y) != (y1 <= y))
            for left, right in zip(crossings[::2], crossings[1::2]):
                for column in range(max(int(left), 0), min(int(right) + 1, size)):
                    filled[row][column] += max(0.0, min(right, column + 1) - max(left, column)) / rows_per_pixel
    return filled


def gradient(top, bottom, start, end):
    def colour(y):
        t = min(1.0, max(0.0, (y - start) / (end - start)))
        return [a + (b - a) * t for a, b in zip(top, bottom)]

    return colour


def pixels(size):
    """Rows of RGBA."""
    if size <= 32:
        base = gradient((36, 48, 74), (36, 48, 74), 0, 100)
        layers = [(SMALL_PEBBLE, gradient((238, 242, 248), (238, 242, 248), 0, 100))]
    else:
        base = gradient((58, 74, 99), (18, 24, 38), 0, 100)
        layers = [
            (PEBBLE, gradient((255, 255, 255), (185, 195, 211), 33, 69)),
            (SHINE, gradient((255, 255, 255), (255, 255, 255), 0, 100)),
        ]
    alpha = coverage(SQUARE, size)
    shapes = [(coverage(path, size), paint) for path, paint in layers]
    rows = []
    for row in range(size):
        y = (row + 0.5) * 100 / size
        line = []
        for column in range(size):
            colour = base(y)
            for cover, paint in shapes:
                k = min(1.0, cover[row][column])
                colour = [c + (p - c) * k for c, p in zip(colour, paint(y))]
            line.append((*(round(c) for c in colour), round(min(1.0, alpha[row][column]) * 255)))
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
    return header + colour + bytes((size + 31) // 32 * 4 * size)


def wizard(size):
    """The installer's corner picture: a plain 24-bit bitmap on white."""
    stride = (size * 3 + 3) // 4 * 4
    body = b""
    for line in reversed(pixels(size)):
        row = b"".join(bytes(round(255 + (c - 255) * a / 255) for c in (b, g, r)) for r, g, b, a in line)
        body += row.ljust(stride, b"\0")
    header = b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54)
    return header + struct.pack("<IiiHHIIiiII", 40, size, size, 1, 24, 0, len(body), 0, 0, 0, 0) + body


def svg():
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
        '<defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3a4a63"/>'
        '<stop offset="1" stop-color="#121826"/></linearGradient><linearGradient id="p" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#b9c3d3"/></linearGradient></defs>'
        '<rect width="100" height="100" rx="23" fill="url(#b)"/>'
        f'<path d="{PEBBLE}Z" fill="url(#p)"/><path d="{SHINE}Z" fill="#fff"/></svg>\n'
    )


def main():
    out = ROOT / "crates" / "island-app" / "assets"
    out.mkdir(parents=True, exist_ok=True)
    images = [(s, bitmap(s)) for s in (16, 20, 24, 32, 40, 48, 64)] + [(256, png(256))]
    offset = 6 + 16 * len(images)
    directory, body = struct.pack("<HHH", 0, 1, len(images)), b""
    for size, data in images:
        directory += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
        body += data
    (out / "galet.ico").write_bytes(directory + body)
    (out / "galet.png").write_bytes(png(256))
    (out / "galet-wizard.bmp").write_bytes(wizard(110))
    site = ROOT / "site" / "app"
    if not site.is_dir():  # the public repository keeps the site one level up
        site = ROOT.parent / "site" / "app"
    if site.is_dir():
        (site / "icon.svg").write_text(svg(), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
