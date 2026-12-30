"""Собирает значки Silqo из трёх граней assets/logo.svg.

Только стандартная библиотека. Запуск: python assets/make_icons.py
"""

import math
import struct
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent

# В исходнике только сплошные многоугольники без преобразований.
svg = ET.parse(HERE / "logo.svg").getroot()
if svg.get("viewBox") != "0 0 256 256":
    raise ValueError("Ожидался viewBox 0 0 256 256")
faces = svg.findall("{http://www.w3.org/2000/svg}polygon")
if len(faces) != 3:
    raise ValueError("Для палитр Silqo нужны три грани")
POLYGONS = [
    [tuple(map(float, p.split(","))) for p in face.attrib["points"].split()]
    for face in faces
]

# Порядок как в ui/app.js и src/app/window_icon.rs.
PALETTES = [
    [face.attrib["fill"] for face in faces],  # Классика
    ["#465477", "#889bc9", "#c5d6fa"],  # Фарфор
    ["#5330d9", "#087bdf", "#16d9d4"],  # Сияние
    ["#aa164f", "#ff5425", "#ffb22e"],  # Закат
    ["#095575", "#02aa9a", "#55edb7"],  # Полярная ночь
]


def render(size, ss=4, palette=PALETTES[0]):
    # Сканируем строки с субпиксельным шагом. Более поздние грани
    # перекрывают ранние, как в SVG. Нулевой индекс — прозрачный фон.
    width = size * ss
    scale = width / 256
    colors = [bytes.fromhex(color[1:]) for color in palette]
    rows = []
    for j in range(size):
        samples = bytearray(width * ss)
        for sub in range(ss):
            y = (j * ss + sub + 0.5) / scale
            for index, polygon in enumerate(POLYGONS, start=1):
                cuts = []
                for (ax, ay), (bx, by) in zip(polygon, polygon[1:] + polygon[:1]):
                    if (ay <= y < by) or (by <= y < ay):
                        x = ax + (bx - ax) * (y - ay) / (by - ay)
                        cuts.append(sub * width + math.ceil(x * scale - 0.5))
                cuts.sort()
                for left, right in zip(cuts[::2], cuts[1::2]):
                    samples[left:right] = bytes([index]) * (right - left)
        row = bytearray()
        for i in range(0, width, ss):
            pixel = b"".join(samples[k:k + ss] for k in range(i, len(samples), width))
            counts = [pixel.count(n) for n in range(1, len(colors) + 1)]
            hits = sum(counts)
            if hits:
                for channel in zip(*colors):
                    row.append(round(sum(c * n for c, n in zip(channel, counts)) / hits))
                row.append(round(255 * hits / (ss * ss)))
            else:
                row += b"\0\0\0\0"
        rows.append(bytes(row))
    return rows


def png(size, rows):
    raw = b"".join(b"\0" + r for r in rows)

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, len(rows), 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def ico(images):
    head = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, blobs = b"", b""
    for size, data in images:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        blobs += data
        offset += len(data)
    return head + entries + blobs


def window_icons():
    images = [render(64, palette=palette) for palette in PALETTES]
    # Отдельные RGBA для tao и одна полоска для интерфейса. Декодер PNG не нужен.
    pixels = b"".join(row for rows in images for row in rows)
    (HERE / "window-icons.rgba.z").write_bytes(zlib.compress(pixels, 9))
    strip = [b"".join(row) for row in zip(*images)]
    (HERE.parent / "ui" / "window-icons.png").write_bytes(png(64 * len(images), strip))


def main():
    window_icons()
    cache = {}

    def get(size):
        if size not in cache:
            cache[size] = png(size, render(size, 6 if size <= 32 else 4 if size <= 256 else 2))
        return cache[size]

    (HERE / "axiom.ico").write_bytes(ico([(s, get(s)) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)]))
    linux = HERE / "linux"
    linux.mkdir(exist_ok=True)
    for size in (16, 24, 32, 48, 64, 128, 256, 512):
        (linux / f"axiom-{size}.png").write_bytes(get(size))
    (HERE / "logo-512.png").write_bytes(get(512))
    print("axiom.ico, logo-512.png и assets/linux/*.png готовы")


if __name__ == "__main__":
    main()
