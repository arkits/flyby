"""Detailed versions of the rest of the fleet, built in Blender.

    Blender -b --factory-startup --python tools/models/fleet.py -- OUT_DIR [PREVIEW_DIR] [NAME ...]

Shapes come from the same lofts and airfoil surfaces as jets.py (F-16,
F/A-18, Su-27), built at the original model's own size and orientation
(s metres aft of its nose, x to the right, z up).  Paint is taken from the
original: every face gets the colour of the nearest polygon of the
original model (assets/screensaver/<NAME>.txt), so each keeps its livery
(Blue Angels, Thunderbirds, Blue Impulse, camouflage).  Canopies, nozzles
and intake ducts keep their own materials.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import bmesh  # noqa: E402
import bpy  # noqa: E402
from mathutils import Vector  # noqa: E402
from mathutils.bvhtree import BVHTree  # noqa: E402

import jets  # noqa: E402
import srf  # noqa: E402
from jets import GLASS, THROAT, Jet, cosine_span, intake_mouth, loft, missile, nozzle, span, surface  # noqa: E402

ASSETS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "screensaver")

STD = {"glass": GLASS, "metal": (96, 92, 88), "inner": (30, 30, 32), "lip": (70, 72, 76), "throat": THROAT}


def glassy(c):
    """The GPU renderer's canopy test (blue, no red or green)."""
    return c[2] > 0.7 * 255 and max(c[0], c[1]) < 0.12 * 255


def livery(jet, src):
    """Paint `jet` from the original model `src` (nearest polygon)."""
    v, polys = srf.load(os.path.join(ASSETS, f"{src}.txt"))
    lo, hi = srf.bounds(v)
    zmax = hi[2]
    ov = [(-x, zmax - z, y) for x, y, z in v]
    mine = [q for part in jet.parts for q in part.v]

    def box(pts):
        a = [min(q[k] for q in pts) for k in range(3)]
        b = [max(q[k] for q in pts) for k in range(3)]
        return a, b

    (ma, mb), (oa, ob) = box(mine), box(ov)
    k = max(mb[i] - ma[i] for i in range(3)) / max(ob[i] - oa[i] for i in range(3))
    cm = [(ma[i] + mb[i]) / 2 for i in range(3)]
    co = [(oa[i] + ob[i]) / 2 for i in range(3)]
    fitted = [Vector([(q[i] - co[i]) * k + cm[i] for i in range(3)]) for q in ov]
    faces, cols, outward = [], [], []
    for vt, col, n, _bri in polys:
        if len(vt) >= 3:
            faces.append(vt)
            cols.append(col)
            # the declared (outward) normal, in these axes
            outward.append(Vector((-n[0], -n[2], n[1])) if n else None)
    tree = BVHTree.FromPolygons(fitted, faces, all_triangles=False)

    # the original's colour boundaries: edges between polygons of different
    # colours, and the outlines of markings laid on top of other polygons
    def nrm_of(vt):
        n = Vector()
        for i in range(len(vt)):
            a, b = fitted[vt[i]], fitted[vt[(i + 1) % len(vt)]]
            n += Vector(((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y)))
        return n.normalized() if n.length > 1e-9 else None

    edges = {}
    for f, (vt, col) in enumerate(zip(faces, cols)):
        for i in range(len(vt)):
            a, b = vt[i], vt[(i + 1) % len(vt)]
            key = (min(a, b), max(a, b))
            edges.setdefault(key, []).append(f)
    by_pos = {}
    for (a, b), fs in edges.items():
        pa, pb = fitted[a], fitted[b]
        if (pa - pb).length < 1e-6:
            continue
        kp = tuple(sorted((tuple(round(c, 3) for c in pa), tuple(round(c, 3) for c in pb))))
        by_pos.setdefault(kp, set()).update(fs)
    seams = []
    for kp, fs in by_pos.items():
        if len({cols[f] for f in fs}) < 2 and len(fs) > 1:
            continue
        if len(fs) == 1 and not any(cols[g] != cols[next(iter(fs))] for g in range(0)):
            # an outline: only a seam if it lies on a polygon of another colour
            f0 = next(iter(fs))
            mid = (Vector(kp[0]) + Vector(kp[1])) / 2
            n0 = nrm_of(faces[f0])
            if n0 is None:
                continue
            under = [h for h in (tree.find_nearest_range(mid, 0.004 * jet.length) or []) if h[2] != f0 and cols[h[2]] != cols[f0]]
            if not under:
                continue
        for f in fs:
            n = nrm_of(faces[f])
            if n is not None:
                seams.append((Vector(kp[0]), Vector(kp[1]), n))
                break

    seams.sort(key=lambda t: -(t[1] - t[0]).length)

    def cuts(bm, part):
        if part.name.startswith(("missile", "canopy", "nozzle", "mouth")):
            return
        half = jet.length / 2
        band = 0.05 * jet.length
        done = [0]
        seen = {}

        def vcol(v):
            if v not in seen:
                seen[v] = colour_at(Vector((v.co.x, v.co.y + half, v.co.z)), v.normal)
            return seen[v]
        budget = 2.2 * len(bm.faces) + 60
        for a, b, n in seams:
            if len(bm.faces) > budget:
                break
            if (b - a).length < 0.012 * jet.length:
                continue
            a2, b2 = Vector((a.x, a.y - half, a.z)), Vector((b.x, b.y - half, b.z))
            d = b2 - a2
            plane = d.cross(n)
            if plane.length < 1e-9:
                continue
            plane.normalize()
            dl = d.length
            dn = d / dl
            near = []
            for f in bm.faces:
                # (only faces whose corners lie on different colours)
                if len({vcol(v) for v in f.verts}) < 2:
                    continue
                c = f.calc_center_median()
                r = max((v.co - c).length for v in f.verts)
                t = (c - a2).dot(dn)
                if t < -0.02 * dl - r or t > 1.02 * dl + r:
                    continue
                tc = min(max(t, 0.0), dl)
                if (c - (a2 + dn * tc)).length > band + r or abs(f.normal.dot(n)) < 0.3:
                    continue
                near.append(f)
            if not near:
                continue
            geom = list({v for f in near for v in f.verts}) + list({e for f in near for e in f.edges}) + near
            bmesh.ops.bisect_plane(bm, geom=geom, plane_co=a2, plane_no=plane, dist=1e-4)
            done[0] += 1

    jet.cuts = cuts
    reach = 0.002 * jet.length

    def facet_normal(i, n):
        m = outward[i] or nrm_of(faces[i]) or n
        m = m if m.dot(n) >= 0 else -m
        return m if m.dot(n) > 0.3 else n

    def facing(i, n):
        return outward[i] is None or outward[i].dot(n) > -0.2

    def nearest_facing(o, n):
        cand = [h for h in tree.find_nearest_range(o, 0.04 * jet.length) or [] if h[2] is not None]
        pool = [h for h in cand if facing(h[2], n)] or cand
        if not pool:
            hit = tree.find_nearest(o)
            return [hit] if hit[2] is not None else []
        d0 = min(h[3] for h in pool)
        return [h for h in pool if h[3] < d0 + 1e-4 * jet.length]

    def colour_at(p, n):
        """What the original showed here, seen from outside along the
        local facet normal: polygons facing away are culled, the nearest
        visible one wins, and of coplanar ones the latest (a marking)."""
        n = Vector(n)
        near = nearest_facing(p + n * reach, n)
        if not near:
            return None
        m = facet_normal(near[0][2], n)
        far = 0.06 * jet.length
        start, d = p + m * far, -m
        eps = 1e-4 * jet.length
        for _ in range(12):
            hit = tree.ray_cast(start, d, 2 * far)
            if hit[2] is None:
                break
            here = [h[2] for h in tree.find_nearest_range(hit[0], eps) or [] if h[2] is not None] or [hit[2]]
            seen = [i for i in here if outward[i] is None or outward[i].dot(m) > 0.0]
            if seen:
                return cols[max(seen)]
            start = hit[0] + d * (2 * eps)
        return cols[max(h[2] for h in near)]

    def painter(jet_, part, raw, cen, nrm):
        if raw in STD or part.name.startswith(("missile", "canopy", "nozzle", "mouth")):
            return jets.paint_face(jet_, part, raw, cen, nrm)
        # the nearest point of the original (an orthogonal projection onto
        # its facet, so it agrees with the seam cuts), looked up from just
        # outside the face so a thin fin finds its own side
        c = colour_at(Vector(cen), Vector(nrm))
        if c is None:
            return "body"
        if glassy(c):
            # livery in the canopy blue: keep it paint
            c = (max(c[0], 33), max(c[1], 33), c[2])
        return c

    jet.painter = painter
    jet.despeckle = True
    jet.paints = dict(STD, body=(200, 200, 200), **getattr(jet, "paints", {}))
    return jet


# ------------------------------------------------------------ aircraft


def new(name, length):
    j = Jet(name, length)
    j.paints = {}
    return j


def canopy(j, s0, s1, w, h, z0, name="canopy"):
    """A bubble from s0 to s1, half width w, rising h above its base z0."""
    d = s1 - s0
    ck = [(s0, 0.06 * w / 0.4, 0.04, 0.02, z0, 2.0), (s0 + 0.15 * d, 0.78 * w, 0.62 * h, 0.04, z0, 2.0),
          (s0 + 0.42 * d, w, h, 0.04, z0, 2.0), (s0 + 0.68 * d, 0.97 * w, 0.9 * h, 0.04, z0 + 0.01, 2.0),
          (s0 + 0.88 * d, 0.72 * w, 0.55 * h, 0.04, z0 + 0.02, 2.0), (s1, 0.22 * w, 0.12 * h, 0.04, z0 + 0.03, 2.0)]
    loft(j.part(name, sharp=80), ck, span(s0, s1, 12), 24, "glass")


def swing(le_root, le_tip, te_root, te_tip, pivot, tip_x=None):
    """Stations for an outer wing panel ((x, s, z) leading-edge points,
    trailing-edge s at root and tip), swept about `pivot` (x, s) until its
    tip is at `tip_x` (None: as given)."""
    def rot(p, th):
        dx, ds = p[0] - pivot[0], p[1] - pivot[1]
        c, s_ = math.cos(th), math.sin(th)
        return (pivot[0] + dx * c - ds * s_, pivot[1] + dx * s_ + ds * c, p[2])

    lr, lt = le_root, le_tip
    tr, tt = (le_root[0], te_root, le_root[2]), (le_tip[0], te_tip, le_tip[2])
    th = 0.0
    if tip_x is not None:
        lo, hi = 0.0, math.radians(80)
        for _ in range(60):
            th = (lo + hi) / 2
            if max(rot(lt, th)[0], rot(tt, th)[0]) > tip_x:
                lo = th
            else:
                hi = th
    lr, lt, tr, tt = (rot(p, th) for p in (lr, lt, tr, tt))

    # slice the rotated planform (lr, lt, tt, tr) at constant x
    quad = [lr, lt, tt, tr]
    xs = [q[0] for q in quad]
    xa, xb = min(xs), max(xs)

    def chord_at(x):
        x = min(max(x, xa + 1e-6), xb - 1e-6)
        hits = []
        for i in range(4):
            a, b = quad[i], quad[(i + 1) % 4]
            if (a[0] - x) * (b[0] - x) <= 0 and abs(b[0] - a[0]) > 1e-9:
                t = (x - a[0]) / (b[0] - a[0])
                hits.append(a[1] + (b[1] - a[1]) * t)
        t = 0.0 if abs(lt[0] - lr[0]) < 1e-9 else min(max((x - lr[0]) / (lt[0] - lr[0]), 0.0), 1.0)
        return min(hits), max(hits), lr[2] + (lt[2] - lr[2]) * t

    # (the root tucked into the glove, as the real panel slides into it)
    x0 = min(xa, pivot[0])
    x1 = 0.5 * (lt[0] + tt[0])
    out = []
    for x in (x0, xa, xa + (x1 - xa) * 0.5, x1):
        if out and x <= out[-1][0][0] + 1e-3:
            continue
        sl, st, zl = chord_at(x)
        out.append(((x, sl, zl), max(st - sl, 0.2)))
    return out


def fuselage(j, keys, stations=36, seg=28, cap0=True, cap1=False):
    loft(j.part("fuselage", sharp=50), keys, cosine_span(keys[0][0], keys[-1][0], stations), seg, "top",
         cap0=cap0, cap1=cap1)


def side_intakes(j, keys, x0, depth=0.6, seg=18, cap1=True):
    for sx in (1, -1):
        loft(j.part(f"intake{sx}", sharp=50), keys, span(keys[0][0], keys[-1][0], 10), seg, "top", cap0=False,
             cap1=cap1, x0=sx * x0)
        intake_mouth(j, keys, keys[0][0], x0=sx * x0, depth=depth, seg=seg)


def fin(j, root, root_chord, tip, tip_chord, thick=0.07, name="fin", cant=0.0):
    nrm = (math.cos(math.radians(cant)), 0, -math.sin(math.radians(cant)))
    surface(j.part(name, sharp=40), [(root, root_chord, nrm), (tip, tip_chord, nrm)], thick, "top", nc=10,
            mirror=root[0] != 0.0)


def wing(j, stations, thick=0.06, name="wing", nc=12):
    surface(j.part(name, sharp=40), stations, thick, "top", nc=nc)


# ------------------------------------------------------------ aircraft


def a6(name="A6", stretch=0.0):
    """Grumman A-6 Intruder (stretch 1.3: the EA-6B Prowler)."""
    L = 11.1 + stretch
    j = new(name, L)
    k = lambda s: s if s < 1.2 else s + stretch  # noqa: E731
    keys = [(0.0, 0.05, 0.05, 0.05, -0.05, 2.0), (0.35, 0.36, 0.32, 0.36, -0.05, 2.0), (0.7, 0.48, 0.45, 0.5, -0.05, 2.0),
            (k(1.25), 0.58, 0.58, 0.62, 0.0, 2.0), (k(2.15), 0.62, 0.62, 0.74, 0.0, 2.2), (k(2.85), 0.62, 0.62, 0.78, 0.0, 2.3),
            (k(4.1), 0.6, 0.55, 0.79, 0.0, 2.3), (k(5.0), 0.55, 0.5, 0.75, 0.0, 2.2), (k(6.15), 0.48, 0.45, 0.62, 0.0, 2.0),
            (k(8.2), 0.34, 0.38, 0.4, 0.05, 2.0), (k(10.2), 0.13, 0.2, 0.14, 0.05, 2.0), (k(11.1), 0.03, 0.04, 0.03, 0.0, 2.0)]
    fuselage(j, keys, stations=38, seg=28)
    # engines in the fuselage cheeks, intakes beside the cockpit
    for sx in (1, -1):
        nk = [(k(1.55), 0.3, 0.3, 0.3, -0.36, 2.4), (k(3.0), 0.34, 0.34, 0.34, -0.38, 2.2), (k(5.0), 0.32, 0.3, 0.3, -0.42, 2.1),
              (k(6.1), 0.26, 0.24, 0.24, -0.44, 2.0)]
        loft(j.part(f"cheek{sx}", sharp=50), nk, span(nk[0][0], nk[-1][0], 10), 16, "top", cap0=False, cap1=False,
             x0=sx * 0.52)
        intake_mouth(j, nk, nk[0][0], x0=sx * 0.52, seg=16, depth=0.5)
        nozzle(j, sx * 0.52, -0.44, k(6.0), k(6.35), 0.25, 0.22, petals=16)
    if stretch:
        canopy(j, 1.3, 2.95, 0.5, 0.62, 0.42)
        canopy(j, 3.25, 4.45, 0.5, 0.6, 0.42, name="canopy2")
    else:
        canopy(j, 1.2, 3.9, 0.52, 0.6, 0.42)
    # refuelling probe ahead of the windscreen
    pk = [(0.6, 0.035, 0.035, 0.035, 1.12, 2.0), (1.25, 0.045, 0.045, 0.045, 0.5, 2.0)]
    loft(j.part("probe", sharp=60), pk, span(0.6, 1.25, 3), 8, "top", x0=0.12)
    wing(j, [((0.6, k(3.35), 0.0), 2.75), ((2.0, k(4.0), 0.0), 2.1), ((5.25, k(5.6), -0.05), 1.0)], 0.08)
    wing(j, [((0.25, k(8.9), 0.1), 1.35), ((2.05, k(9.9), 0.1), 0.7)], 0.07, name="stab", nc=8)
    fin(j, (0.0, k(8.2), 0.45), 2.9, (0.0, k(9.8), 1.75 if not stretch else 1.75), 1.0)
    if stretch:
        # the fin-top receiver pod
        pk = [(10.4, 0.03, 0.03, 0.03, 1.8, 2.0), (10.9, 0.2, 0.2, 0.2, 1.8, 2.0), (12.1, 0.2, 0.2, 0.2, 1.8, 2.0),
              (12.4, 0.08, 0.08, 0.08, 1.8, 2.0)]
        loft(j.part("pod", sharp=50), pk, span(10.4, 12.4, 8), 12, "top")
    return livery(j, name)


def av8b():
    j = new("AV8B", 15.2)
    keys = [(0.0, 0.02, 0.02, 0.02, -0.5, 2.0), (0.9, 0.33, 0.3, 0.3, -0.36, 2.0), (1.7, 0.44, 0.44, 0.45, -0.26, 2.0),
            (2.6, 0.46, 0.6, 0.55, -0.16, 2.0), (3.6, 0.52, 0.62, 0.62, -0.12, 2.2), (5.0, 0.8, 0.74, 0.8, -0.1, 2.6),
            (6.65, 0.86, 0.86, 0.85, 0.0, 2.8), (8.25, 0.88, 0.72, 0.85, -0.05, 2.6), (9.65, 0.7, 0.68, 0.7, 0.1, 2.3),
            (11.6, 0.52, 0.6, 0.5, 0.25, 2.1), (12.5, 0.36, 0.58, 0.4, 0.38, 2.0), (13.8, 0.24, 0.4, 0.3, 0.45, 2.0),
            (15.2, 0.18, 0.2, 0.2, 0.62, 2.0)]
    fuselage(j, keys, stations=40)
    ik = [(3.7, 0.3, 0.55, 0.62, -0.12, 2.8), (5.0, 0.34, 0.6, 0.68, -0.12, 2.6), (6.6, 0.3, 0.55, 0.6, -0.1, 2.4)]
    side_intakes(j, ik, 0.78, depth=0.5, cap1=False)
    # four swivelling nozzles (aft, for forward flight)
    for sx in (1, -1):
        for s0 in (6.1, 8.1):
            nozzle(j, sx * 0.98, -0.45, s0, s0 + 0.7, 0.28, 0.25, petals=14)
    canopy(j, 1.7, 4.05, 0.36, 0.66, 0.44)
    wing(j, [((0.85, 6.3, 0.55), 3.6), ((2.5, 7.8, 0.22), 2.0), ((3.85, 9.2, 0.05), 0.9)], 0.07)
    wing(j, [((0.3, 12.6, 0.42), 1.6), ((2.2, 13.95, 0.15), 0.35)], 0.06, name="stab", nc=8)
    fin(j, (0.0, 11.1, 0.9), 2.4, (0.0, 13.4, 2.85), 0.9)
    return livery(j, "AV8B")


def f1(name="F1", stations=40):
    """Dassault Mirage F1 (the original reuses it for the T-2 in Blue
    Impulse colours)."""
    j = new(name, 18.0)
    keys = [(0.0, 0.02, 0.02, 0.02, 0.15, 2.0), (1.9, 0.28, 0.28, 0.28, 0.25, 2.0), (3.0, 0.42, 0.42, 0.42, 0.3, 2.0),
            (4.5, 0.52, 0.52, 0.55, 0.3, 2.0), (6.5, 0.56, 0.56, 0.6, 0.25, 2.1), (9.5, 0.6, 0.62, 0.7, 0.2, 2.3),
            (12.5, 0.6, 0.6, 0.68, 0.2, 2.3), (14.9, 0.52, 0.52, 0.55, 0.22, 2.1), (15.3, 0.5, 0.5, 0.5, 0.22, 2.0)]
    fuselage(j, keys, stations=stations)
    ik = [(6.8, 0.3, 0.45, 0.45, 0.1, 3.0), (8.5, 0.32, 0.5, 0.5, 0.1, 2.8), (12.0, 0.24, 0.4, 0.4, 0.15, 2.4)]
    side_intakes(j, ik, 0.72)
    for sx in (1, -1):
        nozzle(j, sx * 0.45, -0.05, 14.9, 15.5, 0.4, 0.36, petals=18)
    canopy(j, 3.0, 5.0, 0.4, 0.68, 0.76)
    sk = [(5.0, 0.3, 0.1, 0.05, 0.78, 2.0), (7.5, 0.28, 0.2, 0.05, 0.78, 2.2), (11.5, 0.22, 0.12, 0.05, 0.75, 2.0)]
    loft(j.part("spine", sharp=50), sk, span(5.0, 11.5, 6), 12, "top")
    wing(j, [((0.6, 9.0, 0.5), 4.6), ((2.3, 10.3, 0.45), 3.1), ((4.0, 11.6, 0.4), 1.4)], 0.06)
    for sx in (1, -1):
        missile(j, sx * 4.15, 10.9, 2.2, 0.07, z=0.4)
    wing(j, [((0.5, 15.3, 0.3), 2.3), ((2.3, 16.9, 0.2), 0.9)], 0.06, name="stab", nc=8)
    fin(j, (0.0, 13.2, 0.9), 4.1, (0.0, 16.2, 2.7), 1.0)
    return livery(j, name)


def f117():
    """Lockheed F-117: faceted, so flat-shaded diamond sections."""
    j = new("F117A", 20.4)
    fk = [(0.0, 0.02, 0.02, 0.02, 0.0, 1.0), (2.0, 0.8, 0.6, 0.28, 0.0, 1.0), (4.5, 1.6, 1.15, 0.45, 0.0, 1.0),
          (8.0, 1.95, 0.95, 0.45, 0.0, 1.0), (13.5, 1.7, 0.65, 0.35, 0.0, 1.0), (17.0, 1.1, 0.3, 0.2, 0.05, 1.0)]
    fus = j.part("fuselage", smooth=False)
    loft(fus, fk, [0.0, 2.0, 4.5, 8.0, 13.5, 17.0], 4, "top")
    for p in j.parts:
        p.smooth = False
    wpart = j.part("wing", smooth=False)
    surface(wpart, [((1.7, 5.4, 0.0), 8.4), ((6.7, 16.2, 0.0), 1.1)], 0.03, "top", nc=2)
    tpart = j.part("tails", smooth=False)
    cant = math.radians(40)
    surface(tpart, [((1.2, 15.0, 0.35), 3.0, (math.cos(cant), 0, -math.sin(cant))),
                    ((2.4, 18.4, 1.9), 2.0, (math.cos(cant), 0, -math.sin(cant)))], 0.03, "top", nc=2)
    ck = [(3.2, 0.05, 0.05, 0.02, 0.62, 1.0), (4.2, 0.55, 0.52, 0.04, 0.62, 1.0), (5.2, 0.3, 0.2, 0.04, 0.62, 1.0)]
    loft(j.part("canopy", smooth=False), ck, [3.2, 4.2, 5.2], 4, "glass")
    return livery(j, "F117A")


def f14(name="F14SPRD", swept=False):
    j = new(name, 16.76)
    keys = [(0.0, 0.02, 0.02, 0.02, 0.0, 2.0), (1.0, 0.34, 0.34, 0.34, 0.0, 2.0), (2.6, 0.5, 0.5, 0.52, 0.05, 2.0),
            (4.0, 0.55, 0.62, 0.6, 0.1, 2.1), (5.5, 0.6, 0.6, 0.62, 0.1, 2.2), (7.5, 0.6, 0.55, 0.55, 0.1, 2.2),
            (10.0, 0.5, 0.45, 0.4, 0.15, 2.2), (13.0, 0.42, 0.36, 0.3, 0.15, 2.0), (15.5, 0.32, 0.3, 0.25, 0.1, 2.0),
            (16.6, 0.15, 0.15, 0.12, 0.1, 2.0)]
    fuselage(j, keys, stations=40)
    for sx in (1, -1):
        nk = [(5.4, 0.55, 0.52, 0.55, -0.25, 3.6), (7.0, 0.6, 0.55, 0.6, -0.3, 3.0), (10.0, 0.55, 0.5, 0.55, -0.32, 2.4),
              (14.0, 0.5, 0.48, 0.48, -0.32, 2.0), (15.9, 0.48, 0.46, 0.46, -0.32, 2.0)]
        loft(j.part(f"nacelle{sx}", sharp=50), nk, span(5.4, 15.9, 14), 20, "top", cap0=False, cap1=False, x0=sx * 1.25)
        intake_mouth(j, nk, 5.4, x0=sx * 1.25, seg=20, depth=0.7)
        nozzle(j, sx * 1.25, -0.32, 15.8, 16.7, 0.46, 0.42, petals=20)
    canopy(j, 2.7, 6.6, 0.46, 0.75, 0.7)
    # the glove, and the swing wing pivoting at its tip
    wing(j, [((0.6, 5.5, 0.1), 8.5), ((2.0, 7.6, 0.05), 5.5), ((3.1, 9.4, 0.0), 2.6)], 0.05, name="glove", nc=10)
    wing(j, swing((3.0, 9.4, 0.0), (8.4, 11.7, -0.05), 12.0, 12.55, (2.9, 10.3), 5.17 if swept else None), 0.06)
    for sx in (1, -1):
        fin(j, (sx * 1.3, 11.9, 0.3), 3.6, (sx * 1.48, 14.8, 2.53), 1.3, name=f"fin{sx}", cant=-5 * sx)
    wing(j, [((1.6, 13.3, -0.3), 2.8), ((4.3, 15.9, -0.35), 0.9)], 0.05, name="stab", nc=8)
    return livery(j, name)


def f15():
    j = new("F15", 18.2)
    keys = [(0.0, 0.02, 0.02, 0.02, 0.1, 2.0), (1.0, 0.32, 0.3, 0.3, 0.15, 2.0), (3.0, 0.5, 0.5, 0.45, 0.25, 2.0),
            (4.5, 0.55, 0.65, 0.45, 0.3, 2.1), (6.6, 0.6, 0.62, 0.45, 0.3, 2.3), (9.0, 0.7, 0.55, 0.4, 0.3, 2.6),
            (12.0, 0.7, 0.5, 0.4, 0.3, 2.6), (15.0, 0.55, 0.45, 0.35, 0.3, 2.3), (16.2, 0.3, 0.3, 0.25, 0.3, 2.0)]
    fuselage(j, keys, stations=40)
    for sx in (1, -1):
        nk = [(5.1, 0.5, 0.5, 0.6, 0.05, 4.0), (7.0, 0.52, 0.5, 0.55, 0.05, 3.2), (10.0, 0.5, 0.45, 0.45, 0.15, 2.6),
              (14.0, 0.45, 0.42, 0.42, 0.25, 2.2), (16.1, 0.42, 0.4, 0.4, 0.3, 2.0)]
        loft(j.part(f"nacelle{sx}", sharp=50), nk, span(5.1, 16.1, 14), 20, "top", cap0=False, cap1=False, x0=sx * 0.8)
        intake_mouth(j, nk, 5.1, x0=sx * 0.8, seg=20, depth=0.7)
        nozzle(j, sx * 0.72, 0.31, 16.0, 16.9, 0.42, 0.38, petals=20)
        fin(j, (sx * 1.25, 13.0, 0.9), 3.7, (sx * 1.25, 15.6, 3.7), 1.2, name=f"fin{sx}")
    canopy(j, 3.0, 6.6, 0.46, 0.85, 0.85)
    wing(j, [((1.2, 8.8, 0.35), 5.8), ((4.5, 11.6, 0.3), 3.0), ((6.0, 12.9, 0.25), 1.1)], 0.05)
    wing(j, [((1.5, 15.6, 0.3), 2.4), ((4.0, 17.3, 0.3), 0.9)], 0.05, name="stab", nc=8)
    return livery(j, "F15")


def mig21():
    j = new("MIG21", 14.5)
    keys = [(0.9, 0.45, 0.45, 0.45, 0.05, 2.0), (2.5, 0.55, 0.6, 0.55, 0.05, 2.0), (5.0, 0.6, 0.62, 0.6, 0.05, 2.0),
            (9.5, 0.62, 0.6, 0.6, 0.05, 2.0), (12.5, 0.52, 0.52, 0.52, 0.05, 2.0), (13.25, 0.48, 0.48, 0.48, 0.05, 2.0)]
    fuselage(j, keys, stations=36, cap0=False)
    intake_mouth(j, keys, 0.9, seg=28, depth=0.8)
    cone = [(0.0, 0.01, 0.01, 0.01, 0.05, 2.0), (0.5, 0.16, 0.16, 0.16, 0.05, 2.0), (1.3, 0.3, 0.3, 0.3, 0.05, 2.0)]
    loft(j.part("cone", sharp=60), cone, span(0.0, 1.3, 6), 16, "top", cap1=False)
    canopy(j, 2.9, 4.5, 0.34, 0.6, 0.56)
    sk = [(4.4, 0.3, 0.16, 0.05, 0.56, 2.0), (7.0, 0.26, 0.26, 0.05, 0.56, 2.0), (9.8, 0.2, 0.2, 0.05, 0.56, 2.0),
          (10.6, 0.1, 0.08, 0.05, 0.56, 2.0)]
    loft(j.part("spine", sharp=50), sk, span(4.4, 10.6, 8), 12, "top")
    wing(j, [((0.55, 5.6, -0.05), 4.6), ((2.0, 7.55, -0.08), 2.65), ((3.4, 9.45, -0.1), 0.75)], 0.05)
    fin(j, (0.0, 9.8, 0.55), 3.6, (0.0, 13.1, 2.5), 1.3)
    wing(j, [((0.45, 11.4, 0.0), 1.9), ((1.95, 13.2, 0.0), 0.85)], 0.05, name="stab", nc=8)
    nozzle(j, 0.0, 0.05, 13.0, 13.45, 0.48, 0.44, petals=20)
    return livery(j, "MIG21")


def mig23(name="MIG23SPD", swept=False):
    j = new(name, 16.8)
    keys = [(0.0, 0.02, 0.02, 0.02, 0.0, 2.0), (1.0, 0.3, 0.32, 0.3, 0.05, 2.0), (2.0, 0.42, 0.45, 0.4, 0.1, 2.0),
            (3.0, 0.5, 0.55, 0.45, 0.15, 2.0), (4.6, 0.55, 0.62, 0.5, 0.15, 2.2), (6.0, 0.6, 0.7, 0.65, 0.1, 2.4),
            (9.0, 0.62, 0.7, 0.7, 0.05, 2.4), (12.0, 0.62, 0.6, 0.7, 0.0, 2.3), (14.5, 0.55, 0.55, 0.6, 0.0, 2.1),
            (15.6, 0.52, 0.52, 0.52, 0.0, 2.0)]
    fuselage(j, keys, stations=40)
    ik = [(4.6, 0.35, 0.45, 0.55, 0.1, 4.0), (6.0, 0.38, 0.45, 0.55, 0.05, 3.2), (9.0, 0.35, 0.4, 0.45, 0.0, 2.6),
          (11.5, 0.25, 0.3, 0.3, 0.0, 2.2)]
    side_intakes(j, ik, 0.85, depth=0.6)
    canopy(j, 2.9, 4.7, 0.4, 0.55, 0.62)
    wing(j, [((0.8, 5.4, 0.45), 5.8), ((2.0, 8.8, 0.45), 2.4)], 0.05, name="glove", nc=10)
    wing(j, swing((2.0, 8.8, 0.45), (7.3, 10.45, 0.35), 11.2, 11.1, (2.0, 9.3), 4.29 if swept else None), 0.05)
    fin(j, (0.0, 10.4, 0.8), 5.0, (0.0, 15.3, 3.0), 0.8)
    vpart = j.part("ventral", sharp=40)
    surface(vpart, [((0.0, 12.0, -0.6), 3.0, (1, 0, 0)), ((0.0, 14.2, -1.75), 1.0, (1, 0, 0))], 0.06, "bottom", nc=6,
            mirror=False)
    wing(j, [((0.6, 14.0, 0.1), 2.0), ((2.9, 15.9, 0.0), 0.6)], 0.05, name="stab", nc=8)
    nozzle(j, 0.0, 0.0, 15.5, 16.3, 0.5, 0.45, petals=20)
    return livery(j, name)


def mirage2000():
    j = new("MRG2000", 13.5)
    keys = [(0.0, 0.02, 0.02, 0.02, 0.15, 2.0), (1.0, 0.22, 0.22, 0.22, 0.2, 2.0), (2.2, 0.36, 0.38, 0.32, 0.25, 2.0),
            (3.5, 0.45, 0.55, 0.4, 0.3, 2.0), (4.6, 0.5, 0.6, 0.45, 0.35, 2.1), (7.0, 0.55, 0.6, 0.55, 0.35, 2.3),
            (10.0, 0.55, 0.55, 0.55, 0.35, 2.3), (12.4, 0.52, 0.52, 0.52, 0.4, 2.0)]
    fuselage(j, keys, stations=36)
    ik = [(4.5, 0.25, 0.38, 0.38, 0.3, 2.2), (6.5, 0.3, 0.42, 0.42, 0.3, 2.2), (9.5, 0.2, 0.3, 0.3, 0.32, 2.0)]
    side_intakes(j, ik, 0.74, depth=0.5)
    canopy(j, 2.2, 4.5, 0.36, 0.55, 0.6)
    wing(j, [((0.6, 5.8, 0.2), 5.6), ((2.4, 8.4, 0.15), 3.05), ((4.15, 10.9, 0.1), 0.6)], 0.05)
    fin(j, (0.0, 9.5, 0.95), 3.4, (0.0, 12.4, 3.4), 0.7)
    nozzle(j, 0.0, 0.4, 12.3, 13.5, 0.5, 0.45, petals=20)
    return livery(j, "MRG2000")


def t400():
    """Beechjet / T-400 trainer."""
    j = new("T400", 15.19)
    keys = [(0.0, 0.02, 0.02, 0.02, 0.0, 2.0), (0.8, 0.35, 0.3, 0.3, 0.1, 2.0), (2.0, 0.64, 0.6, 0.45, 0.3, 2.0),
            (3.5, 0.75, 0.75, 0.6, 0.4, 2.0), (8.0, 0.78, 0.75, 0.6, 0.4, 2.0), (11.0, 0.6, 0.62, 0.45, 0.5, 2.0),
            (13.5, 0.2, 0.26, 0.15, 0.9, 2.0), (13.9, 0.05, 0.05, 0.05, 1.0, 2.0)]
    fuselage(j, keys, stations=40, seg=28)
    ck = [(2.25, 0.3, 0.04, 0.02, 0.86, 2.0), (2.7, 0.56, 0.22, 0.04, 0.86, 2.0), (3.3, 0.6, 0.28, 0.04, 0.86, 2.0),
          (3.5, 0.5, 0.22, 0.04, 0.86, 2.0)]
    loft(j.part("canopy", sharp=80), ck, span(2.25, 3.5, 6), 24, "glass")
    wing(j, [((0.75, 6.0, -0.15), 3.2), ((2.5, 6.8, -0.05), 2.3), ((6.6, 8.15, 0.15), 0.85)], 0.07)
    for sx in (1, -1):
        nk = [(8.0, 0.3, 0.3, 0.3, 0.8, 2.0), (8.4, 0.34, 0.34, 0.34, 0.8, 2.0), (10.4, 0.3, 0.3, 0.3, 0.8, 2.0),
              (10.9, 0.26, 0.26, 0.26, 0.8, 2.0)]
        loft(j.part(f"nacelle{sx}", sharp=50), nk, span(8.0, 10.9, 8), 18, "top", cap0=False, cap1=False, x0=sx * 1.3)
        intake_mouth(j, nk, 8.0, x0=sx * 1.3, seg=18, depth=0.4)
        nozzle(j, sx * 1.3, 0.8, 10.8, 11.1, 0.26, 0.23, petals=16)
    surface(j.part("pylons", sharp=40), [((0.7, 8.7, 0.75), 1.4), ((1.05, 8.8, 0.78), 1.2)], 0.12, "top", nc=6)
    fin(j, (0.0, 11.2, 1.0), 3.0, (0.0, 14.0, 3.15), 1.1)
    wing(j, [((0.05, 13.6, 3.2), 1.55), ((2.55, 14.55, 3.25), 0.65)], 0.05, name="stab", nc=8)
    return livery(j, "T400")


def t4():
    """Kawasaki T-4 (Blue Impulse)."""
    j = new("T4BLUE", 12.2)
    keys = [(0.0, 0.02, 0.02, 0.02, 0.05, 2.0), (0.5, 0.25, 0.22, 0.22, 0.08, 2.0), (1.5, 0.42, 0.4, 0.36, 0.12, 2.0),
            (3.0, 0.48, 0.5, 0.45, 0.15, 2.0), (4.5, 0.55, 0.6, 0.55, 0.15, 2.2), (7.0, 0.6, 0.62, 0.55, 0.15, 2.3),
            (9.5, 0.5, 0.55, 0.45, 0.2, 2.2), (11.2, 0.25, 0.4, 0.2, 0.4, 2.0), (12.0, 0.05, 0.1, 0.05, 0.5, 2.0)]
    fuselage(j, keys, stations=38)
    ik = [(3.7, 0.3, 0.42, 0.45, 0.05, 3.0), (5.5, 0.33, 0.45, 0.48, 0.05, 2.6), (9.3, 0.28, 0.35, 0.35, 0.05, 2.2)]
    side_intakes(j, ik, 0.76, depth=0.5, cap1=False)
    for sx in (1, -1):
        nozzle(j, sx * 0.62, 0.0, 9.2, 9.75, 0.3, 0.27, petals=16)
    canopy(j, 1.7, 5.5, 0.45, 0.88, 0.52)
    wing(j, [((0.6, 5.0, 0.55), 3.3), ((2.6, 6.0, 0.35), 2.5), ((5.05, 7.2, 0.05), 1.2)], 0.07)
    fin(j, (0.0, 8.5, 0.9), 2.9, (0.0, 11.0, 3.4), 0.6)
    wing(j, [((0.3, 10.0, 0.55), 1.6), ((2.25, 11.1, 0.5), 0.8)], 0.05, name="stab", nc=8)
    return livery(j, "T4BLUE")


def tu160(name="TU160SPD", swept=False):
    j = new(name, 52.99)
    keys = [(0.0, 0.05, 0.05, 0.05, 1.3, 2.0), (3.0, 1.0, 0.9, 0.8, 1.5, 2.0), (7.0, 1.6, 1.4, 1.2, 1.7, 2.0),
            (12.0, 2.0, 1.6, 1.4, 1.7, 2.0), (20.0, 2.0, 1.5, 1.5, 1.5, 2.2), (35.0, 1.8, 1.4, 1.4, 1.5, 2.2),
            (45.0, 1.3, 1.3, 1.1, 1.8, 2.0), (50.0, 0.6, 0.8, 0.5, 2.2, 2.0), (53.0, 0.1, 0.15, 0.1, 2.4, 2.0)]
    fuselage(j, keys, stations=44, seg=28)
    ck = [(4.3, 0.2, 0.05, 0.02, 2.55, 2.0), (5.3, 0.75, 0.45, 0.04, 2.55, 2.0), (6.8, 0.8, 0.5, 0.04, 2.6, 2.0),
          (8.0, 0.4, 0.12, 0.04, 2.7, 2.0)]
    loft(j.part("canopy", sharp=80), ck, span(4.3, 8.0, 8), 24, "glass")
    # blended glove, and the swing wing pivoting at its tip
    wing(j, [((1.6, 9.0, 1.4), 26.0), ((4.6, 18.0, 1.3), 17.0), ((7.6, 27.0, 1.2), 8.0)], 0.06, name="glove", nc=10)
    wing(j, swing((7.6, 27.0, 1.2), (21.0, 34.4, 1.0), 35.0, 37.0, (7.6, 29.0), 11.81 if swept else None), 0.05)
    for sx in (1, -1):
        nk = [(24.5, 1.3, 0.8, 0.8, -0.35, 3.5), (27.0, 1.4, 0.9, 0.9, -0.35, 3.5), (36.0, 1.35, 0.85, 0.85, -0.4, 3.0),
              (39.0, 1.25, 0.75, 0.75, -0.55, 2.5)]
        loft(j.part(f"pod{sx}", sharp=50), nk, span(24.5, 39.0, 14), 24, "top", cap0=False, cap1=True, x0=sx * 2.82)
        intake_mouth(j, nk, 24.5, x0=sx * 2.82, seg=24, depth=1.5)
        for x in (1.75, 3.89):
            nozzle(j, sx * x, -0.6, 38.6, 39.6, 0.55, 0.5, petals=18)
    fin(j, (0.0, 35.0, 3.0), 15.0, (0.0, 48.2, 9.9), 2.3, thick=0.06)
    wing(j, [((0.6, 44.0, 3.6), 8.5), ((9.4, 49.0, 3.6), 1.8)], 0.05, name="stab", nc=8)
    return livery(j, name)


def viggen():
    j = new("VIGGEN", 15.55)
    keys = [(0.0, 0.02, 0.02, 0.02, -0.6, 2.0), (1.0, 0.3, 0.3, 0.3, -0.4, 2.0), (2.5, 0.42, 0.45, 0.42, -0.2, 2.0),
            (4.2, 0.55, 0.6, 0.55, -0.1, 2.2), (6.0, 0.6, 0.65, 0.7, -0.1, 2.4), (10.0, 0.6, 0.62, 0.75, -0.1, 2.4),
            (13.0, 0.55, 0.6, 0.7, -0.05, 2.2), (14.9, 0.46, 0.5, 0.5, -0.05, 2.0)]
    fuselage(j, keys, stations=38)
    ik = [(4.2, 0.3, 0.45, 0.5, -0.1, 3.0), (6.0, 0.33, 0.48, 0.52, -0.1, 2.6), (10.0, 0.25, 0.35, 0.4, -0.1, 2.2)]
    side_intakes(j, ik, 0.8, depth=0.5)
    canopy(j, 2.4, 4.8, 0.4, 0.62, 0.42)
    wing(j, [((0.85, 4.4, 0.35), 3.4), ((2.65, 7.0, 0.3), 0.85)], 0.05, name="canard", nc=8)
    wing(j, [((0.85, 8.4, -0.25), 6.6), ((3.0, 11.4, -0.3), 3.6), ((5.2, 14.0, -0.35), 1.0)], 0.05)
    fin(j, (0.0, 10.2, 0.8), 4.3, (0.0, 13.9, 2.65), 0.8)
    nozzle(j, 0.0, -0.05, 14.8, 15.55, 0.48, 0.44, petals=20)
    return livery(j, "VIGGEN")


def f86():
    j = new("F86BLUE", 11.5)
    keys = [
        (0.00, 0.30, 0.30, 0.30, -0.04, 2.0),
        (0.40, 0.46, 0.46, 0.48, -0.05, 2.0),
        (1.40, 0.66, 0.62, 0.70, -0.06, 2.0),
        (2.70, 0.74, 0.72, 0.76, -0.06, 2.1),
        (4.50, 0.75, 0.72, 0.75, -0.06, 2.1),
        (6.00, 0.74, 0.72, 0.74, -0.04, 2.1),
        (7.60, 0.68, 0.68, 0.64, 0.0, 2.0),
        (8.80, 0.58, 0.58, 0.50, 0.04, 2.0),
        (10.0, 0.42, 0.44, 0.40, 0.08, 2.0),
        (10.9, 0.34, 0.36, 0.34, 0.10, 2.0),
    ]
    loft(j.part("fuselage", sharp=50), keys, cosine_span(0.0, 10.9, 34), 28, "top", cap0=False, cap1=False)
    intake_mouth(j, keys, 0.0, seg=28, depth=0.9)
    ck = [(1.55, 0.06, 0.04, 0.02, 0.55, 2.0), (2.0, 0.30, 0.42, 0.04, 0.55, 2.0), (2.8, 0.38, 0.68, 0.04, 0.56, 2.0),
          (3.6, 0.37, 0.56, 0.04, 0.58, 2.0), (4.3, 0.24, 0.26, 0.04, 0.60, 2.0), (4.8, 0.08, 0.06, 0.04, 0.62, 2.0)]
    jets_part = j.part("canopy", sharp=80)
    loft(jets_part, ck, span(1.55, 4.8, 12), 24, "glass")
    # dorsal ridge from the canopy to the fin
    sk = [(4.4, 0.22, 0.06, 0.05, 0.60, 2.0), (6.5, 0.18, 0.10, 0.05, 0.62, 2.0), (9.0, 0.14, 0.08, 0.05, 0.56, 2.0)]
    loft(j.part("spine", sharp=50), sk, span(4.4, 9.0, 6), 12, "top")
    # 35-degree swept wing, low on the body
    surface(j.part("wing", sharp=40), [((0.6, 3.0, -0.32), 2.95), ((2.2, 4.35, -0.36), 2.4), ((5.75, 6.4, -0.30), 1.55)],
            0.09, "top", nc=12)
    surface(j.part("fin", sharp=40), [((0.0, 8.7, 0.55), 2.35, (1, 0, 0)), ((0.0, 10.5, 2.78), 0.9, (1, 0, 0))],
            0.08, "top", nc=10, mirror=False)
    surface(j.part("stab", sharp=40), [((0.25, 9.9, 0.9), 1.35), ((1.95, 10.85, 0.94), 0.65)], 0.07, "top", nc=8)
    nozzle(j, 0.0, 0.10, 10.7, 11.15, 0.34, 0.30, petals=20)
    return livery(j, "F86BLUE")


def angels():
    j = jets.f18()
    j.name = "ANGELS"
    return livery(j, "ANGELS")


def thunder():
    j = jets.f16()
    j.name = "THUNDER"
    return livery(j, "THUNDER")


FLEET = {
    "A6": a6,
    "EA6B": lambda: a6("EA6B", 1.3),
    "AV8B": av8b,
    "F1": f1,
    "T2BLUE": lambda: f1("T2BLUE", stations=30),
    "F117A": f117,
    "F14SPRD": f14,
    "F14SWBK": lambda: f14("F14SWBK", swept=True),
    "F15": f15,
    "F86BLUE": f86,
    "MIG21": mig21,
    "MIG23SPD": mig23,
    "MIG23WBK": lambda: mig23("MIG23WBK", swept=True),
    "MRG2000": mirage2000,
    "T400": t400,
    "T4BLUE": t4,
    "TU160SPD": tu160,
    "TU160WBK": lambda: tu160("TU160WBK", swept=True),
    "VIGGEN": viggen,
    "ANGELS": angels,
    "THUNDER": thunder,
}


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else ["."]
    out_dir = argv[0]
    prev = argv[1] if len(argv) > 1 and not argv[1].isupper() else None
    # the rest now come from public-domain models (cc0.py); name them to
    # rebuild this script's versions
    names = [a for a in argv[1:] if a.isupper()] or ["F1", "T2BLUE", "T4BLUE", "T400"]
    for name in names:
        jet = FLEET[name]()
        jets.build(jet, out_dir)
        if prev:
            jets.preview(jet, prev)
