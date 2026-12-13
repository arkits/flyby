"""Detailed F-16, F/A-18 and Su-27 for the GPU renderer, built in Blender.

    Blender -b --factory-startup --python tools/models/jets.py -- OUT_DIR [PREVIEW_DIR]

Each aircraft is assembled from lofted fuselage sections, airfoil-section
wings and tails, intakes, nozzles, a canopy and wing-tip missiles, at real
size, and written as OUT_DIR/<NAME>.glb.  The engine fits each onto the
original model's bounding box (`engine::model::import`).

Coordinates while building: s metres aft of the nose, x to the right,
z up.  Blender gets (x, s - L/2, z), so the nose points to -Y,
which the glTF exporter turns into +Z forward with +Y up.
"""

import math
import sys

import bmesh
import bpy

# ---------------------------------------------------------------- colours


def lin(c):
    c = c / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


MATS = {}


def mat(name, srgb, glow=False):
    """A material; `glow` makes it emissive (the importer draws its faces
    bright, like the original's `BRI` nozzle faces)."""
    if name not in MATS:
        m = bpy.data.materials.new(name)
        rgba = (lin(srgb[0]), lin(srgb[1]), lin(srgb[2]), 1.0)
        m.diffuse_color = rgba
        m.use_nodes = True
        bsdf = m.node_tree.nodes.get("Principled BSDF")
        if bsdf:
            bsdf.inputs["Base Color"].default_value = rgba
            bsdf.inputs["Roughness"].default_value = 0.5
            if glow:
                bsdf.inputs["Emission Color"].default_value = rgba
                bsdf.inputs["Emission Strength"].default_value = 1.0
        MATS[name] = m
    return MATS[name]


# the glowing back of a nozzle's throat (emissive)
THROAT = (210, 72, 36)

# the GPU renderer treats this blue as canopy glazing
GLASS = (7, 22, 199)


def hash2(x, y):
    v = math.sin(x * 12.9898 + y * 78.233) * 43758.5453
    return v - math.floor(v)


def vnoise(x, y):
    ix, iy = math.floor(x), math.floor(y)
    fx, fy = x - ix, y - iy
    fx, fy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
    a, b = hash2(ix, iy), hash2(ix + 1, iy)
    c, d = hash2(ix, iy + 1), hash2(ix + 1, iy + 1)
    return a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy


# ---------------------------------------------------------------- builder


class Part:
    """One mesh object: vertices in (x, s, z), quads/tris, a paint per face."""

    def __init__(self, name, smooth=True, sharp=35.0):
        self.name, self.smooth, self.sharp = name, smooth, sharp
        self.v, self.f, self.m = [], [], []

    def vert(self, p):
        self.v.append(p)
        return len(self.v) - 1

    def face(self, idx, paint):
        self.f.append(idx)
        self.m.append(paint)


class Jet:
    def __init__(self, name, length):
        self.name, self.length = name, length
        self.parts = []

    def part(self, *a, **k):
        p = Part(*a, **k)
        self.parts.append(p)
        return p


def interp(keys, s):
    """Piecewise Catmull-Rom through key tuples (s, *values)."""
    if s <= keys[0][0]:
        return keys[0][1:]
    if s >= keys[-1][0]:
        return keys[-1][1:]
    i = max(j for j in range(len(keys) - 1) if keys[j][0] <= s)
    k0, k1 = keys[max(i - 1, 0)], keys[i]
    k2, k3 = keys[i + 1], keys[min(i + 2, len(keys) - 1)]
    t = (s - k1[0]) / (k2[0] - k1[0])
    out = []
    for c in range(1, len(k1)):
        p0, p1, p2, p3 = k0[c], k1[c], k2[c], k3[c]
        v = 0.5 * (2 * p1 + (p2 - p0) * t + (2 * p0 - 5 * p1 + 4 * p2 - p3) * t * t + (3 * p1 - p0 - 3 * p2 + p3) * t ** 3)
        # (no overshoot between keys)
        v = min(max(v, min(p1, p2)), max(p1, p2))
        out.append(v)
    return out


def ring(w, ht, hb, z0, n, seg, x0=0.0, nb=None):
    """Superellipse section: half width w, height ht above / hb below z0."""
    nb = nb or n
    pts = []
    for k in range(seg):
        a = 2 * math.pi * k / seg
        c, s = math.cos(a), math.sin(a)
        e = 2.0 / (n if s >= 0 else nb)
        x = x0 + w * math.copysign(abs(c) ** e, c)
        z = z0 + (ht if s >= 0 else hb) * math.copysign(abs(s) ** e, s)
        pts.append((x, z))
    return pts


def loft(part, keys, stations, seg, paint, cap0=True, cap1=True, x0=0.0):
    """keys: (s, w, ht, hb, z0, n[, nb]); stations: the s values to sample."""
    rings = []
    for s in stations:
        k = interp(keys, s)
        w, ht, hb, z0, n = k[:5]
        nb = k[5] if len(k) > 5 else n
        rings.append([part.vert((x, s, z)) for x, z in ring(w, ht, hb, z0, n, seg, x0, nb)])
    for i in range(len(rings) - 1):
        a, b = rings[i], rings[i + 1]
        for k in range(seg):
            q = [a[k], a[(k + 1) % seg], b[(k + 1) % seg], b[k]]
            part.face(q, paint)
    if cap0:
        part.face(list(reversed(rings[0])), paint)
    if cap1:
        part.face(rings[-1], paint)
    return rings


def span(a, b, n):
    return [a + (b - a) * i / n for i in range(n + 1)]


def cosine_span(a, b, n):
    """Denser at both ends (nose and tail)."""
    return [a + (b - a) * 0.5 * (1 - math.cos(math.pi * i / n)) for i in range(n + 1)]


def airfoil(t):
    """NACA 00xx half thickness at chord fraction t (thickness 1)."""
    return 5 * (0.2969 * math.sqrt(t) - 0.126 * t - 0.3516 * t * t + 0.2843 * t ** 3 - 0.1036 * t ** 4)


def surface(part, stations, thick, paint, nc=10, mirror=True, normal=(0, 0, 1)):
    """A lifting surface through spanwise stations (le point (x, s, z),
    chord along +s); thickness along `normal` (or the station's own)."""
    ts = [0.5 * (1 - math.cos(math.pi * i / nc)) for i in range(nc + 1)]
    for side in ([1, -1] if mirror else [1]):
        grid = []
        for st in stations:
            (x, s, z), chord = st[0], st[1]
            nrm = st[2] if len(st) > 2 else normal
            col_top, col_bot = [], []
            for t in ts:
                h = airfoil(t) * thick * chord * 0.5
                px, ps, pz = x + nrm[0] * h, s + chord * t, z + nrm[2] * h
                col_top.append(part.vert((side * px, ps, pz)))
                px, ps, pz = x - nrm[0] * h, s + chord * t, z - nrm[2] * h
                col_bot.append(part.vert((side * px, ps, pz)))
            grid.append((col_top, col_bot))
        for i in range(len(grid) - 1):
            (t0, b0), (t1, b1) = grid[i], grid[i + 1]
            for j in range(nc):
                for a, b, flip in ((t0, t1, False), (b0, b1, True)):
                    q = [a[j], a[j + 1], b[j + 1], b[j]]
                    if flip ^ (side < 0):
                        q.reverse()
                    part.face(q, paint)
        # root and tip caps
        for k, (top, bot) in ((0, grid[0]), (-1, grid[-1])):
            ring_ = top + list(reversed(bot[1:-1]))
            if (k == 0) ^ (side < 0):
                ring_.reverse()
            part.face(ring_, paint)


def missile(jet, x, s0, length, r, z=0.0, body=(232, 232, 226), tip=(70, 72, 72)):
    p = jet.part(f"missile{x:+.1f}", sharp=30)
    keys = [(s0, 0.01, 0.01, 0.01, z, 2), (s0 + 0.35, r * 0.8, r * 0.8, r * 0.8, z, 2), (s0 + 0.7, r, r, r, z, 2),
            (s0 + length, r, r, r, z, 2)]
    seg = 10
    rings = loft(p, keys, span(s0, s0 + length, 6), seg, "body", x0=x)
    for k, f in enumerate(p.f):
        cen = sum(p.v[i][1] for i in f) / len(f)
        p.m[k] = "tip" if cen < s0 + 0.5 else "body"
    # cruciform fins at the tail and canards behind the seeker
    for fs, fc, fh in ((s0 + length - 0.55, 0.5, r * 3.2), (s0 + 0.9, 0.25, r * 2.2)):
        for ang in (45, 135, 225, 315):
            a = math.radians(ang)
            d = (math.cos(a), 0, math.sin(a))
            root = (x + d[0] * r, fs, z + d[2] * r)
            tipp = (x + d[0] * fh, fs + fc * 0.5, z + d[2] * fh)
            nrm = (-d[2], 0, d[0])
            surface(p, [(root, fc, nrm), (tipp, fc * 0.5, nrm)], 0.06, "body", nc=3, mirror=False)
    return rings


def nozzle(jet, x, z, s0, s1, r0, r1, metal=(98, 92, 86), inner=(38, 34, 32), petals=18):
    """A converging nozzle with a dark recessed throat (open-looking)."""
    p = jet.part(f"nozzle{x:+.1f}", sharp=25)
    keys = [(s0, r0, r0, r0, z, 2), (s0 + (s1 - s0) * 0.4, r0 * 0.98, r0 * 0.98, r0 * 0.98, z, 2), (s1, r1, r1, r1, z, 2)]
    rings = loft(p, keys, span(s0, s1, 4), petals, "metal", cap0=False, cap1=False, x0=x)
    # the lip turns inwards to a dark throat a little forward
    lip = rings[-1]
    inner_ring = [p.vert((x + (p.v[i][0] - x) * 0.8, s1 - 0.08, z + (p.v[i][2] - z) * 0.8)) for i in lip]
    for k in range(petals):
        p.face([lip[k], lip[(k + 1) % petals], inner_ring[(k + 1) % petals], inner_ring[k]], "metal")
    throat = [p.vert((x + (p.v[i][0] - x) * 0.72, s1 - 0.5, z + (p.v[i][2] - z) * 0.72)) for i in lip]
    for k in range(petals):
        p.face([inner_ring[k], inner_ring[(k + 1) % petals], throat[(k + 1) % petals], throat[k]], "inner")
    p.face(throat, "throat")
    jet.paints.setdefault("metal", metal)
    jet.paints.setdefault("inner", inner)
    jet.paints.setdefault("throat", THROAT)


def intake_mouth(jet, keys, s, paint="inner", x0=0.0, depth=0.6, seg=16):
    """A lip turning into an open loft's front, then a dark duct."""
    p = jet.part(f"mouth{x0:+.1f}{s:.1f}", smooth=False)
    k = interp(keys, s)
    w, ht, hb, z0, n = k[:5]
    pts = ring(w, ht, hb, z0, n, seg, x0)
    at = lambda f, ds: [p.vert((x0 + (x - x0) * f, s + ds, z0 + (z - z0) * f)) for x, z in pts]
    outer, lip, back = at(1.0, 0.0), at(0.86, 0.06), at(0.8, depth)
    for i in range(seg):
        j2 = (i + 1) % seg
        p.face([outer[i], outer[j2], lip[j2], lip[i]], "lip")
        p.face([lip[i], lip[j2], back[j2], back[i]], paint)
    p.face(back, paint)


# ------------------------------------------------------------ aircraft


def f16():
    j = Jet("F16", 15.03)
    j.paints = {"top": (128, 133, 138), "dark": (96, 103, 110), "bottom": (150, 155, 160),
                "radome": (88, 94, 100), "glass": GLASS, "metal": (96, 92, 88), "inner": (30, 30, 32),
                "lip": (60, 64, 68), "frame": (70, 74, 78)}
    L = j.length
    fus = j.part("fuselage", sharp=50)
    keys = [
        (0.00, 0.02, 0.02, 0.02, -0.05, 2.0),
        (0.50, 0.20, 0.20, 0.20, -0.04, 2.0),
        (1.40, 0.36, 0.36, 0.36, -0.02, 2.0),
        (2.30, 0.46, 0.47, 0.48, 0.0, 2.0),
        (3.20, 0.52, 0.52, 0.56, 0.0, 2.1),
        (4.40, 0.58, 0.56, 0.64, 0.0, 2.3),
        (5.60, 0.66, 0.60, 0.70, 0.0, 2.5),
        (7.00, 0.76, 0.66, 0.72, 0.0, 2.7),
        (8.80, 0.78, 0.70, 0.70, 0.0, 2.6),
        (10.6, 0.74, 0.64, 0.62, 0.0, 2.3),
        (12.4, 0.64, 0.56, 0.56, 0.0, 2.0),
        (13.9, 0.54, 0.50, 0.50, 0.0, 2.0),
    ]
    loft(fus, keys, cosine_span(0.0, 13.9, 34), 28, "top", cap1=True)
    # chin intake, open at the front
    ik = [(4.75, 0.50, 0.32, 0.30, -0.80, 3.2), (6.0, 0.52, 0.34, 0.30, -0.78, 3.0),
          (8.0, 0.54, 0.32, 0.30, -0.68, 2.8), (10.2, 0.46, 0.25, 0.25, -0.45, 2.4)]
    loft(j.part("intake", sharp=50), ik, span(4.75, 10.2, 10), 20, "bottom", cap0=False)
    intake_mouth(j, ik, 4.75, seg=20)
    # canopy bubble and its frame
    ck = [(2.45, 0.06, 0.04, 0.02, 0.42, 2.0), (3.0, 0.30, 0.30, 0.04, 0.42, 2.0), (3.8, 0.38, 0.44, 0.04, 0.42, 2.0),
          (4.7, 0.39, 0.42, 0.04, 0.42, 2.0), (5.5, 0.33, 0.30, 0.04, 0.44, 2.0), (6.2, 0.10, 0.08, 0.04, 0.48, 2.0)]
    loft(j.part("canopy", sharp=80), ck, span(2.45, 6.2, 12), 24, "glass")
    # dorsal spine behind the canopy
    sk = [(5.6, 0.30, 0.10, 0.05, 0.50, 2.0), (7.0, 0.40, 0.24, 0.05, 0.50, 2.4), (9.6, 0.38, 0.22, 0.05, 0.52, 2.4),
          (11.4, 0.22, 0.10, 0.05, 0.48, 2.0)]
    loft(j.part("spine", sharp=50), sk, span(5.6, 11.4, 8), 16, "top")
    # wing with leading-edge root extension; tip launchers
    w = j.part("wing", sharp=40)
    surface(w, [((0.55, 5.1, -0.02), 6.5), ((1.30, 7.75, -0.02), 3.95), ((4.72, 10.62, -0.02), 1.08)], 0.045, "top", nc=12)
    for sx in (1, -1):
        missile(j, sx * 4.92, 8.2, 3.0, 0.064, z=-0.02)
    # tail: fin with a dorsal fairing, anhedral stabilators, ventral fins
    surface(j.part("fin", sharp=40), [((0.0, 9.55, 0.55), 3.3, (1, 0, 0)), ((0.0, 12.15, 3.45), 1.25, (1, 0, 0))],
            0.05, "top", nc=10, mirror=False)
    surface(j.part("stab", sharp=40), [((0.62, 11.9, -0.05), 2.55), ((2.82, 13.5, -0.42), 0.95)], 0.05, "top", nc=8)
    surface(j.part("ventral", sharp=40), [((0.48, 10.3, -0.55), 1.4, (0.95, 0, 0.3)), ((0.72, 11.0, -1.15), 0.7, (0.95, 0, 0.3))],
            0.06, "bottom", nc=6)
    nozzle(j, 0.0, 0.0, 13.8, 15.0, 0.53, 0.43, petals=24)
    return j


def f18():
    j = Jet("F18", 17.07)
    j.paints = {"top": (124, 132, 140), "dark": (104, 112, 120), "bottom": (158, 164, 170),
                "radome": (100, 106, 112), "glass": GLASS, "metal": (92, 88, 84), "inner": (30, 30, 32),
                "lip": (60, 64, 68)}
    fus = j.part("fuselage", sharp=50)
    keys = [
        (0.00, 0.02, 0.02, 0.02, 0.0, 2.0),
        (0.70, 0.24, 0.24, 0.24, 0.0, 2.0),
        (1.80, 0.42, 0.42, 0.42, 0.0, 2.0),
        (3.00, 0.54, 0.56, 0.58, 0.0, 2.1),
        (4.60, 0.62, 0.62, 0.66, 0.0, 2.3),
        (6.40, 0.70, 0.64, 0.66, 0.0, 2.5),
        (8.40, 0.98, 0.62, 0.62, 0.0, 2.9),
        (10.6, 1.22, 0.58, 0.60, 0.0, 3.2),
        (13.2, 1.20, 0.52, 0.52, 0.0, 3.0),
        (15.6, 1.05, 0.44, 0.44, -0.05, 2.8),
        (16.0, 1.00, 0.42, 0.42, -0.05, 2.8),
    ]
    loft(fus, keys, cosine_span(0.0, 16.0, 36), 32, "top")
    # leading-edge extensions, thin and long
    surface(j.part("lerx", sharp=40), [((0.5, 3.3, 0.12), 8.6), ((1.25, 6.0, 0.1), 5.6), ((2.0, 8.6, 0.08), 3.6)],
            0.03, "top", nc=10)
    # side intakes under the extensions
    for sx in (1, -1):
        ik = [(6.6, 0.36, 0.36, 0.30, -0.42, 3.4), (7.6, 0.40, 0.38, 0.30, -0.42, 3.2), (10.5, 0.44, 0.36, 0.30, -0.38, 2.8),
              (12.6, 0.36, 0.26, 0.26, -0.30, 2.4)]
        loft(j.part(f"intake{sx}", sharp=50), ik, span(6.6, 12.6, 10), 18, "bottom", cap0=False, x0=sx * 1.02)
        intake_mouth(j, ik, 6.6, x0=sx * 1.02, seg=18)
    ck = [(2.6, 0.06, 0.04, 0.02, 0.50, 2.0), (3.3, 0.34, 0.32, 0.04, 0.50, 2.0), (4.2, 0.42, 0.46, 0.04, 0.50, 2.0),
          (5.3, 0.42, 0.44, 0.04, 0.50, 2.0), (6.2, 0.34, 0.30, 0.04, 0.52, 2.0), (7.0, 0.10, 0.08, 0.04, 0.55, 2.0)]
    loft(j.part("canopy", sharp=80), ck, span(2.6, 7.0, 12), 24, "glass")
    sk = [(6.4, 0.34, 0.10, 0.05, 0.56, 2.0), (8.2, 0.46, 0.24, 0.05, 0.56, 2.4), (12.0, 0.44, 0.18, 0.05, 0.52, 2.4),
          (14.4, 0.26, 0.08, 0.05, 0.44, 2.0)]
    loft(j.part("spine", sharp=50), sk, span(6.4, 14.4, 8), 16, "top")
    surface(j.part("wing", sharp=40), [((1.0, 8.4, 0.0), 4.6), ((2.0, 9.0, 0.0), 4.1), ((5.7, 10.85, 0.0), 1.65)],
            0.05, "top", nc=12)
    for sx in (1, -1):
        missile(j, sx * 5.86, 9.6, 3.0, 0.064)
    # canted twin fins
    cant = math.radians(20)
    nrm = (math.cos(cant), 0, -math.sin(cant))
    surface(j.part("fins", sharp=40), [((1.0, 10.9, 0.45), 3.3, nrm), ((1.0 + 2.6 * math.tan(cant), 13.1, 3.05), 1.35, nrm)],
            0.05, "top", nc=10)
    surface(j.part("stab", sharp=40), [((1.15, 13.7, -0.12), 2.75), ((3.35, 15.15, -0.02), 1.0)], 0.05, "top", nc=8)
    for sx in (1, -1):
        nozzle(j, sx * 0.56, -0.08, 15.9, 17.07, 0.46, 0.40, petals=18)
    return j


def su27():
    j = Jet("SU27", 21.94)
    j.paints = {"top": (176, 192, 204), "dark": (96, 128, 162), "mid": (132, 154, 178), "bottom": (190, 204, 214),
                "radome": (214, 216, 210), "glass": GLASS, "metal": (110, 100, 92), "inner": (34, 32, 30),
                "lip": (70, 76, 82)}
    fus = j.part("fuselage", sharp=50)
    keys = [
        (0.00, 0.02, 0.02, 0.02, -0.15, 2.0),
        (0.80, 0.28, 0.28, 0.28, -0.12, 2.0),
        (2.20, 0.50, 0.50, 0.50, -0.05, 2.0),
        (3.60, 0.66, 0.66, 0.66, 0.0, 2.1),
        (5.40, 0.78, 0.74, 0.72, 0.0, 2.3),
        (7.40, 0.98, 0.74, 0.62, 0.0, 2.6),
        (10.0, 1.30, 0.66, 0.40, 0.0, 3.0),
        (13.5, 1.30, 0.56, 0.34, 0.0, 3.0),
        (16.5, 1.00, 0.44, 0.30, 0.0, 2.6),
        (18.5, 0.46, 0.30, 0.26, 0.0, 2.2),
        (21.0, 0.22, 0.18, 0.16, 0.0, 2.0),
        (21.94, 0.10, 0.08, 0.08, 0.0, 2.0),
    ]
    loft(fus, keys, cosine_span(0.0, 21.94, 40), 32, "top")
    # ogival leading-edge extensions into the wing
    surface(j.part("lerx", sharp=40), [((0.7, 6.0, 0.02), 7.6), ((1.6, 9.0, 0.0), 5.0), ((2.4, 11.3, 0.0), 3.6)],
            0.03, "top", nc=10)
    # engine nacelles under the body, intakes well forward
    for sx in (1, -1):
        nk = [(7.6, 0.46, 0.40, 0.40, -0.72, 3.6), (9.0, 0.52, 0.44, 0.46, -0.72, 3.2), (12.0, 0.58, 0.52, 0.52, -0.64, 2.4),
              (16.0, 0.60, 0.56, 0.56, -0.54, 2.1), (19.6, 0.56, 0.54, 0.54, -0.48, 2.0)]
        loft(j.part(f"nacelle{sx}", sharp=50), nk, span(7.6, 19.6, 14), 20, "bottom", cap0=False, cap1=False, x0=sx * 1.42)
        intake_mouth(j, nk, 7.6, x0=sx * 1.42, seg=20)
        nozzle(j, sx * 1.42, -0.48, 19.5, 20.75, 0.56, 0.50, petals=20)
    ck = [(3.3, 0.06, 0.04, 0.02, 0.56, 2.0), (4.0, 0.36, 0.34, 0.04, 0.58, 2.0), (5.0, 0.44, 0.50, 0.04, 0.58, 2.0),
          (6.2, 0.44, 0.46, 0.04, 0.60, 2.0), (7.1, 0.36, 0.30, 0.04, 0.62, 2.0), (7.9, 0.12, 0.08, 0.04, 0.66, 2.0)]
    loft(j.part("canopy", sharp=80), ck, span(3.3, 7.9, 12), 24, "glass")
    sk = [(7.2, 0.36, 0.12, 0.05, 0.62, 2.0), (9.5, 0.52, 0.22, 0.05, 0.56, 2.4), (14.0, 0.42, 0.12, 0.05, 0.50, 2.2),
          (17.0, 0.20, 0.04, 0.05, 0.40, 2.0)]
    loft(j.part("spine", sharp=50), sk, span(7.2, 17.0, 8), 16, "top")
    surface(j.part("wing", sharp=40), [((1.2, 9.8, -0.02), 6.8), ((2.4, 11.3, -0.02), 5.5), ((7.0, 15.55, -0.06), 1.6)],
            0.045, "top", nc=12)
    for sx in (1, -1):
        missile(j, sx * 7.18, 14.2, 3.4, 0.08, z=-0.06)
    # twin fins on the nacelles, ventral fins below them
    surface(j.part("fins", sharp=40), [((1.62, 13.0, 0.0), 3.9, (1, 0, 0)), ((1.75, 16.3, 3.6), 1.45, (1, 0, 0))],
            0.05, "top", nc=10)
    surface(j.part("ventral", sharp=40), [((1.55, 15.4, -1.0), 1.6, (1, 0, 0.1)), ((1.62, 16.1, -1.75), 0.8, (1, 0, 0.1))],
            0.06, "bottom", nc=6)
    surface(j.part("stab", sharp=40), [((2.0, 17.0, -0.36), 3.1), ((4.65, 19.35, -0.36), 1.05)], 0.05, "top", nc=8)
    return j


# ------------------------------------------------------------ paint & export


def paint_face(jet, part, paint, cen, nrm):
    """Final paint for a face: undersides lighter, camouflage on top."""
    x, s, z = cen
    if paint in ("glass", "metal", "inner", "lip", "throat"):
        return paint
    if part.name.startswith("missile"):
        return "tip" if paint == "tip" else "mbody"
    if part.name == "fuselage" and s < {"F16": 1.9, "F18": 2.5, "SU27": 2.6}[jet.name]:
        return "radome"
    under = nrm[2] < -0.35
    if under:
        return "bottom"
    if jet.name == "SU27":
        v = vnoise(x * 0.28 + 3.0, s * 0.22) + 0.35 * vnoise(x * 0.9, s * 0.7 + 9.0)
        return "dark" if v > 0.95 else ("mid" if v > 0.62 else "top")
    if jet.name == "F16":
        # two-tone grey: darker on the spine, wing roots and fin
        v = vnoise(x * 0.35 + 7.0, s * 0.3) + 0.3 * vnoise(x, s + 4.0)
        return "dark" if v > 0.92 else "top"
    return "top"


def despeckle(me, passes=2):
    """Majority filter over edge neighbours: no one-face specks or
    single-face notches in transferred paint."""
    by_edge = {}
    for poly in me.polygons:
        for ek in poly.edge_keys:
            by_edge.setdefault(ek, []).append(poly.index)
    nbrs = [set() for _ in me.polygons]
    for faces in by_edge.values():
        for a in faces:
            nbrs[a].update(f for f in faces if f != a)
    for _ in range(passes):
        cur = [p.material_index for p in me.polygons]
        for poly in me.polygons:
            ns = nbrs[poly.index]
            if len(ns) < 3:
                continue
            count = {}
            for f in ns:
                count[cur[f]] = count.get(cur[f], 0) + 1
            m, c = max(count.items(), key=lambda t: t[1])
            if m != cur[poly.index] and c >= len(ns) - 1 and count.get(cur[poly.index], 0) <= 1:
                poly.material_index = m


def build(jet, out_dir):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    MATS.clear()
    paints = dict(jet.paints)
    paints.update({"mbody": (226, 228, 224), "tip": (74, 76, 76)})
    tris = 0
    for part in jet.parts:
        me = bpy.data.meshes.new(part.name)
        bm = bmesh.new()
        L = jet.length
        vs = [bm.verts.new((x, s - L / 2, z)) for x, s, z in part.v]
        bm.verts.ensure_lookup_table()
        layer = bm.faces.layers.int.new("paint")
        kinds = sorted(set(part.m))
        for f, p in zip(part.f, part.m):
            idx = []
            for i in f:
                if not idx or idx[-1] != i:
                    idx.append(i)
            if len(set(idx)) < 3:
                continue
            try:
                face = bm.faces.new([vs[i] for i in dict.fromkeys(idx)])
            except ValueError:
                continue
            face[layer] = kinds.index(p)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
        if getattr(jet, "cuts", None):
            jet.cuts(bm, part)
        bm.to_mesh(me)
        bm.free()
        ob = bpy.data.objects.new(part.name, me)
        bpy.context.scene.collection.objects.link(ob)
        # outward normals, then paint by the final face orientation
        bpy.context.view_layer.objects.active = ob
        ob.select_set(True)
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.mesh.select_all(action="SELECT")
        bpy.ops.mesh.normals_make_consistent(inside=False)
        bpy.ops.object.mode_set(mode="OBJECT")
        ob.select_set(False)
        slots = []
        layer_data = me.attributes["paint"].data
        for k, poly in enumerate(me.polygons):
            c = poly.center
            n = poly.normal
            raw = kinds[layer_data[k].value]
            painter = getattr(jet, "painter", None) or paint_face
            name = painter(jet, part, raw, (c.x, c.y + jet.length / 2, c.z), (n.x, n.y, n.z))
            if isinstance(name, tuple):
                # a colour of its own (taken from the original model)
                rgb = name
                name = "c%02x%02x%02x" % rgb
                paints[name] = rgb
            if name not in slots:
                slots.append(name)
                me.materials.append(mat(f"{jet.name}_{name}", paints[name], glow=name == "throat"))
            poly.material_index = slots.index(name)
        if getattr(jet, "despeckle", False) and not part.name.startswith(("missile", "canopy", "nozzle", "mouth")):
            despeckle(me)
        if part.smooth:
            me.shade_smooth()
            me.set_sharp_from_angle(angle=math.radians(part.sharp))
        tris += sum(len(p.vertices) - 2 for p in me.polygons)
    path = f"{out_dir}/{jet.name}.glb"
    bpy.ops.export_scene.gltf(filepath=path, export_format="GLB", export_yup=True, export_apply=True,
                              export_normals=True, export_materials="EXPORT")
    print(f"{jet.name}: {tris} triangles -> {path}")


def preview(jet, out):
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE"
    scene.render.resolution_x, scene.render.resolution_y = 900, 900
    world = bpy.data.worlds.new("w")
    world.color = (0.5, 0.55, 0.62)
    scene.world = world
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 4.0
    sun.rotation_euler = (math.radians(40), math.radians(20), math.radians(30))
    scene.collection.objects.link(sun)
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    cam.data.type = "ORTHO"
    cam.data.ortho_scale = jet.length * 1.05
    scene.collection.objects.link(cam)
    scene.camera = cam
    views = {"top": ((0, 0, 40), (0, 0, 0)), "side": ((40, 0, 0), (math.radians(90), 0, math.radians(90))),
             "front": ((0, -40, 0), (math.radians(90), 0, 0)),
             "persp": ((22, -20, 14), (math.radians(62), 0, math.radians(48)))}
    for name, (loc, rot) in views.items():
        cam.location, cam.rotation_euler = loc, rot
        scene.render.filepath = f"{out}/{jet.name}_{name}.png"
        bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else ["."]
    out_dir = argv[0]
    for make in (f16, f18, su27):
        jet = make()
        build(jet, out_dir)
        if len(argv) > 1:
            preview(jet, argv[1])
