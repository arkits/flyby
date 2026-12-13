"""Read FLYBY2 .srf models (assets/screensaver/*.txt) for the Blender tools.

Returns vertices (x, y, z) in the model's frame (z forward, y up) and
polygons as (vertex indices, (r, g, b), normal or None, bright)."""


def load(path):
    verts, polys = [], []
    lines = [l.split() for l in open(path, encoding="latin-1")]
    i = 0
    while i < len(lines):
        a = lines[i]
        i += 1
        if not a or a[0].startswith("#"):
            continue
        if a[0] == "VER" and len(a) >= 4:
            verts.append((float(a[1]), float(a[2]), float(a[3])))
        elif a[0] == "FAC":
            col, nrm, vt, bri = (255, 255, 255), None, [], False
            while i < len(lines):
                b = lines[i]
                i += 1
                if not b:
                    continue
                if b[0] == "END":
                    break
                if b[0] == "COL":
                    c = int(b[1])
                    col = (((c >> 5) & 31) * 255 // 31, ((c >> 10) & 31) * 255 // 31, (c & 31) * 255 // 31)
                elif b[0] == "NOR":
                    n = tuple(float(v) for v in b[4:7])
                    if any(abs(v) > 1e-6 for v in n):
                        l = sum(v * v for v in n) ** 0.5
                        nrm = tuple(v / l for v in n)
                elif b[0] == "VER":
                    vt += [int(v) for v in b[1:]]
                elif b[0] == "BRI":
                    bri = True
            polys.append((vt, col, nrm, bri))
    return verts, polys


def bounds(verts):
    lo = [min(v[k] for v in verts) for k in range(3)]
    hi = [max(v[k] for v in verts) for k in range(3)]
    return lo, hi
