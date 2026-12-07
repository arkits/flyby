#!/usr/bin/env python3
"""Compare two binary PPM (P6) files pixel by pixel.

usage: python3 -I ppmdiff.py a.ppm b.ppm [diff.ppm]
Prints the number of differing pixels and their bounding box; optionally
writes a diff image (differences in red over a dimmed copy of a.ppm).
Exit status 0 when identical, 1 otherwise.
"""
import sys


def load(p):
    with open(p, "rb") as f:
        data = f.read()
    parts = data.split(b"\n", 3)
    w, h = map(int, parts[1].split())
    return w, h, parts[3]


def main():
    wa, ha, a = load(sys.argv[1])
    wb, hb, b = load(sys.argv[2])
    if (wa, ha) != (wb, hb):
        print("size mismatch", (wa, ha), (wb, hb))
        return 1
    n = 0
    x0 = y0 = 1 << 30
    x1 = y1 = -1
    samples = []
    out = bytearray(len(a))
    for i in range(0, len(a), 3):
        pa, pb = a[i:i + 3], b[i:i + 3]
        if pa != pb:
            n += 1
            x, y = (i // 3) % wa, (i // 3) // wa
            x0, y0, x1, y1 = min(x0, x), min(y0, y), max(x1, x), max(y1, y)
            if len(samples) < 8:
                samples.append(((x, y), tuple(pa), tuple(pb)))
            out[i:i + 3] = b"\xff\x00\x00"
        else:
            out[i:i + 3] = bytes(c // 3 for c in pa)
    if n == 0:
        print("identical")
        return 0
    print("%d pixels differ, bbox x=%d..%d y=%d..%d" % (n, x0, x1, y0, y1))
    for s in samples:
        print("  at %s: %s vs %s" % s)
    if len(sys.argv) > 3:
        with open(sys.argv[3], "wb") as f:
            f.write(b"P6\n%d %d\n255\n" % (wa, ha))
            f.write(out)
    return 1


if __name__ == "__main__":
    sys.exit(main())
