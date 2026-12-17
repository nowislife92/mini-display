#!/usr/bin/env python3
"""Rasterize the Mini Display A2 geometry and verify committed package icons."""
from functools import lru_cache
from math import hypot

import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(__file__).resolve().parent / "icons"
SOURCE = ROOT / "assets/logo"

PNG_SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
ICO_SIZES = [16, 24, 32, 48, 64, 256]
# (type, pixel size) — PNG-payload ICNS entries.
ICNS_TYPES = [
    (b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128),
    (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024),
    (b"ic11", 32), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512),
]


@lru_cache(None)
def render(tray, size):
    # Analytic coverage along the edges of the two rounded rectangles and dot.
    scale = (72 if tray else 100) / size
    origin = 14 if tray else 0
    px = bytearray()
    def cover(distance):
        return min(1, max(0, 0.5 - distance / scale))
    for y in range(size):
        for x in range(size):
            u, v = origin + (x + .5)*scale, origin + (y + .5)*scale
            a,b = abs(u-50), abs(v-50)
            d = hypot(u-69,v-31)
            edge = hypot(max(a-11,0),max(b-11,0))-11
            ink = max(cover(abs(edge)-3.5)*cover(13.5-d),cover(d-8.5))
            if tray:
                px.extend((0,0,0,round(255*ink)))
            else:
                tile = cover(hypot(max(a-27,0),max(b-27,0))-23)
                white = round(17+227*ink)
                px.extend((white,white,round(17+225*ink),round(255*tile)))
    return bytes(px)


def png(size, rgba):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    stride = size * 4
    raw = b"".join(b"\x00" + rgba[y * stride : (y + 1) * stride] for y in range(size))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico(images):
    """PNG-payload ICO (Vista+)."""
    head = struct.pack("<HHH", 0, 1, len(images))
    offset = len(head) + 16 * len(images)
    entries, blobs = b"", b""
    for size, data in images:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset + len(blobs))
        blobs += data
    return head + entries + blobs


def icns(entries):
    body = b"".join(kind + struct.pack(">I", 8 + len(data)) + data for kind, data in entries)
    return b"icns" + struct.pack(">I", 8 + len(body)) + body


def png_pixels(data):
    """Raw scanlines of one of our PNGs (8-bit RGBA, filter 0), for --check:
    compressed bytes can differ between zlib builds, pixels can't."""
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    i, idat, size = 8, b"", None
    while i < len(data):
        (n,) = struct.unpack(">I", data[i : i + 4])
        kind, payload = data[i + 4 : i + 8], data[i + 8 : i + 8 + n]
        if kind == b"IHDR":
            size = struct.unpack(">II", payload[:8])
        elif kind == b"IDAT":
            idat += payload
        i += 12 + n
    return size, zlib.decompress(idat)


def embedded(path):
    """(size, png bytes) inside our .ico / .icns."""
    data = path.read_bytes()
    out = []
    if path.suffix == ".ico":
        (count,) = struct.unpack("<H", data[4:6])
        for k in range(count):
            dim, _, _, _, _, _, n, off = struct.unpack("<BBBBHHII", data[6 + 16 * k : 22 + 16 * k])
            out.append((dim or 256, data[off : off + n]))
    else:
        i = 8
        while i < len(data):
            (n,) = struct.unpack(">I", data[i + 4 : i + 8])
            out.append((dict(ICNS_TYPES)[data[i : i + 4]], data[i + 8 : i + n]))
            i += n
    return out


def check(body):
    files = [(OUT / f"clawdmeter-{s}.png", s, (OUT / f"clawdmeter-{s}.png").read_bytes()) for s in PNG_SIZES]
    files += [(OUT / "clawdmeter.ico", s, d) for s, d in embedded(OUT / "clawdmeter.ico")]
    files += [(OUT / "clawdmeter.icns", s, d) for s, d in embedded(OUT / "clawdmeter.icns")]
    stale = sorted({str(path.relative_to(ROOT)) for path, size, data in files if png_pixels(data) != png_pixels(png(size, render(body, size)))})
    if len(embedded(OUT / "clawdmeter.ico")) != len(ICO_SIZES) or len(embedded(OUT / "clawdmeter.icns")) != len(ICNS_TYPES):
        stale.append("entry count")
    if stale:
        print("icons differ from the A2 geometry, rerun tools/packaging/make_icons.py: " + ", ".join(stale))
        return 1
    print(f"icons match the A2 geometry ({len(files)} images)")
    return 0


def main():
    body = False
    if sys.argv[1:] == ["--check"]:
        return check(body)
    pngs = {}

    def get(size):
        if size not in pngs:
            pngs[size] = png(size, render(body, size))
        return pngs[size]

    SOURCE.mkdir(parents=True, exist_ok=True)
    (SOURCE / "mini-display.png").write_bytes(get(1024))
    for size, suffix in [(18, ""), (36, "@2x")]:
        (SOURCE / f"tray{suffix}.png").write_bytes(png(size, render(True, size)))
    OUT.mkdir(parents=True, exist_ok=True)
    for size in PNG_SIZES:
        (OUT / f"clawdmeter-{size}.png").write_bytes(get(size))
    (OUT / "clawdmeter.ico").write_bytes(ico([(s, get(s)) for s in ICO_SIZES]))
    (OUT / "clawdmeter.icns").write_bytes(icns([(t, get(s)) for t, s in ICNS_TYPES]))
    print(f"wrote {len(PNG_SIZES)} PNGs, clawdmeter.ico, clawdmeter.icns to {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
