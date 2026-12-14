"""Aircraft from public-domain (CC0) models, for the GPU renderer.

    Blender -b --factory-startup --python tools/models/cc0.py -- SRC_DIR OUT_DIR [NAME ...]

SRC_DIR holds the source models as fetched by `fetch_cc0.py` (one
`<SOURCE>.glb` each, see `SOURCES` there).  Each is turned into what the
engine's glTF importer (`src/engine/model.rs`) takes:

- one colour per face: the texture under each face, sampled in Blender
  (the importer reads materials' base colours only), with canopy glazing
  in the blue the renderer turns into glass;
- the nose along -Y (glTF +Z), whatever the source's direction;
- a glowing disc in each exhaust, where the original has its bright
  nozzle faces (the renderer's engine flames sit on them);
- no landing gear (the engine adds wheels on the ground), cockpit
  interior or tiny fittings;
- under `engine::model::MAX_TRIANGLES`, by collapse decimation;
- one material per 15-bit colour (the importer's precision).

Variants: display-team liveries are repainted from the original game's
model (each face takes the colour of the original's polygon under it);
swing-wing aircraft get their outer wings turned to the sweep of the
original's two versions.
"""

import json
import math
import os
import struct
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import srf  # noqa: E402

ASSETS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "screensaver")

# the importer's limit is 12000; a little room for safety
TARGET = 11400

# the GPU renderer treats this blue as canopy glazing (`gpu::scene::glass_colour`)
GLASS = (7, 22, 199)

# Swing wings, in the source's metres (nose -y, wheels on z = 0): the
# outer panels are the pieces starting outboard of `pivot_x` within the
# wing's height band `z` (not the glove or the tailplane).  Each version is
# swept to the span / length of the original game's model of its name.
WINGS = {
    "F14": {"pivot_x": 3.2, "z": (2.1, 2.7)},
    "MIG23": {"pivot_x": 2.0, "z": (1.95, 2.6)},
    "TU160": {"pivot_x": 9.3, "z": (3.7, 4.6)},
}

# Canopies modelled open, parked: which end the hinge is at.
CANOPY = {"MIG21": "front", "MIG23": "rear", "VIGGEN": "rear"}

# NAME: (source model, options)
#   livery: repaint from the original model of that name
AIRCRAFT = {
    "A6": ("A6", {}),
    "EA6B": ("EA6B", {}),
    "AV8B": ("AV8B", {}),
    "F117A": ("F117A", {}),
    "F14SPRD": ("F14", {"wings": True}),
    "F14SWBK": ("F14", {"wings": True}),
    "F15": ("F15", {}),
    "F16": ("F16", {}),
    "THUNDER": ("F16", {"livery": "THUNDER"}),
    "F18": ("F18", {}),
    "ANGELS": ("F18", {"livery": "ANGELS"}),
    "F86BLUE": ("F86", {"livery": "F86BLUE"}),
    "MIG21": ("MIG21", {}),
    "MIG23SPD": ("MIG23", {"wings": True}),
    "MIG23WBK": ("MIG23", {"wings": True}),
    "MRG2000": ("MRG2000", {}),
    "SU27": ("SU27", {}),
    "TU160SPD": ("TU160", {"wings": True}),
    "TU160WBK": ("TU160", {"wings": True}),
    "VIGGEN": ("VIGGEN", {}),
}


def lin(c):
    c = c / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


# ---------------------------------------------------------------- reading


def gltf_json(path):
    with open(path, "rb") as f:
        data = f.read()
    n = struct.unpack_from("<I", data, 12)[0]
    return json.loads(data[20 : 20 + n])


def image_of(mat):
    """The image feeding the material's base colour (any path), if any."""
    if not mat or not mat.node_tree:
        return None
    for node in mat.node_tree.nodes:
        if node.type == "TEX_IMAGE" and node.image:
            return node.image
    return None


PIXELS = {}


def pixels(img):
    if img.name not in PIXELS:
        w, h = img.size
        a = np.empty(w * h * 4, dtype=np.float32)
        img.pixels.foreach_get(a)
        PIXELS[img.name] = a.reshape(h, w, 4)
    return PIXELS[img.name]


def sample(img, uvs):
    """sRGB colour (0..255) and alpha: the texels under a face's corners and
    centre, averaged (the image is stored sRGB, as Blender gives it)."""
    a = pixels(img)
    h, w = a.shape[:2]
    pts = list(uvs) + [Vector((sum(u.x for u in uvs) / len(uvs), sum(u.y for u in uvs) / len(uvs)))]
    # (corners pulled a little towards the centre: no bleeding from the
    # next island of the atlas)
    c = pts[-1]
    acc = np.zeros(4)
    for p in pts:
        q = c + (p - c) * 0.6
        x = int((q.x % 1.0) * w) % w
        y = int((q.y % 1.0) * h) % h
        acc += a[y, x]
    acc /= len(pts)
    return tuple(float(v) * 255.0 for v in acc[:3]), float(acc[3])


def load(path):
    """The source as one bmesh in world space, with a face colour (sRGB
    0..255) and a glazing flag."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    PIXELS.clear()
    meta = gltf_json(path)
    modes = {m.get("name"): m.get("alphaMode", "OPAQUE") for m in meta.get("materials", [])}
    factors = {m.get("name"): m.get("pbrMetallicRoughness", {}).get("baseColorFactor", [1, 1, 1, 1])
               for m in meta.get("materials", [])}
    bpy.ops.import_scene.gltf(filepath=path)
    out = bmesh.new()
    col_layers = [out.faces.layers.float.new(k) for k in ("r", "g", "b")]
    glass_layer = out.faces.layers.int.new("glass")
    for ob in [o for o in bpy.context.scene.objects if o.type == "MESH"]:
        me = ob.data
        bm = bmesh.new()
        bm.from_mesh(me)
        bm.transform(ob.matrix_world)
        uv = bm.loops.layers.uv.active
        cols = {}
        for f in bm.faces:
            mat = me.materials[f.material_index] if me.materials else None
            name = mat.name if mat else None
            img = image_of(mat)
            fac = factors.get(name, [1, 1, 1, 1])
            if img is not None and uv is not None:
                c, alpha = sample(img, [l[uv].uv for l in f.loops])
            else:
                c, alpha = (204.0, 204.0, 204.0), 1.0
            # the factor multiplies in linear light; a grey-ish factor is
            # close enough applied to sRGB with a power
            c = tuple(min(255.0, c[i] * fac[i] ** (1 / 2.2)) for i in range(3))
            glass = modes.get(name) == "BLEND" and alpha * fac[3] < 0.9
            cols[f.index] = (c, glass)
        # copy into the combined mesh
        vmap = {v: out.verts.new(v.co) for v in bm.verts}
        for f in bm.faces:
            try:
                nf = out.faces.new([vmap[v] for v in f.verts])
            except ValueError:
                continue
            c, glass = cols[f.index]
            for k in range(3):
                nf[col_layers[k]] = c[k]
            nf[glass_layer] = int(glass)
        bm.free()
    # (the source goes: only the combined mesh is written out)
    for ob in list(bpy.data.objects):
        bpy.data.objects.remove(ob)
    for me in list(bpy.data.meshes):
        bpy.data.meshes.remove(me)
    out.verts.index_update()
    out.faces.index_update()
    out.verts.ensure_lookup_table()
    out.faces.ensure_lookup_table()
    return out


# ---------------------------------------------------------------- cleaning


def islands(bm):
    """Connected pieces: lists of faces."""
    seen = set()
    out = []
    for f0 in bm.faces:
        if f0.index in seen:
            continue
        stack, comp = [f0], []
        seen.add(f0.index)
        while stack:
            f = stack.pop()
            comp.append(f)
            for e in f.edges:
                for g in e.link_faces:
                    if g.index not in seen:
                        seen.add(g.index)
                        stack.append(g)
        out.append(comp)
    return out


def box(verts):
    lo = Vector([min(v.co[i] for v in verts) for i in range(3)])
    hi = Vector([max(v.co[i] for v in verts) for i in range(3)])
    return lo, hi


def orient(bm):
    """Nose to -Y, centred, wheels on z = 0.  The tail is the end the fin
    top is at."""
    bm.verts.ensure_lookup_table()
    lo, hi = box(bm.verts)
    top = max(bm.verts, key=lambda v: v.co.z).co
    mid = (lo + hi) / 2
    m = Matrix.Translation((-mid.x, -mid.y, -lo.z))
    if top.y < mid.y:
        m = Matrix.Rotation(math.pi, 4, "Z") @ m
    bm.transform(m)


def clean(bm, name):
    """Drop the landing gear, the cockpit behind the glazing and specks."""
    glass_layer = bm.faces.layers.int["glass"]
    bm.verts.index_update()
    bm.faces.index_update()
    bm.faces.ensure_lookup_table()
    lo, hi = box(bm.verts)
    length = hi.y - lo.y
    height = hi.z - lo.z
    parts = islands(bm)
    info = []
    for comp in parts:
        vs = {v for f in comp for v in f.verts}
        a, b = box(vs)
        glass = sum(f[glass_layer] for f in comp) > 0.5 * len(comp)
        info.append((comp, a, b, glass, len(comp)))

    # the airframe's underside, to tell what hangs below it: ray casts up
    # from below onto the big pieces (the skin)
    big = [p for p in info if (p[2] - p[1]).length > 0.25 * length and not p[3]]
    skin_faces = [f for p in big for f in p[0]]
    skin = BVHTree.FromPolygons([v.co.copy() for v in bm.verts], [[v.index for v in f.verts] for f in skin_faces])

    def underside(x, y):
        hit = skin.ray_cast(Vector((x, y, lo.z - 1.0)), Vector((0, 0, 1)))
        return hit[0].z if hit[0] is not None else None

    # wheels: pieces that reach the ground
    wheels = [p for p in info if p[1].z < lo.z + 0.03 * height and (p[2] - p[1]).length < 0.2 * length]
    reach = max(0.9, 0.06 * length)
    drop = set()
    for k, (comp, a, b, glass, n) in enumerate(info):
        c = (a + b) / 2
        if (b - a).length < 0.004 * length:
            drop.add(k)  # specks: bolts, lamps
            continue
        if any(p is info[k] for p in wheels):
            drop.add(k)
            continue
        rgb = [sum(f[bm.faces.layers.float[ch]] for f in comp) / n for ch in "rgb"]
        if (b - a).length < 0.15 * length and rgb[0] > 140 and rgb[1] < 90 and rgb[2] < 90 and min(b - a) > 0.05:
            drop.add(k)  # red "remove before flight" covers (not flat decals)
            continue
        near_wheel = any(abs(c.x - (w[1].x + w[2].x) / 2) < reach and abs(c.y - (w[1].y + w[2].y) / 2) < 1.8 * reach
                         for w in wheels)
        if near_wheel and (b - a).length < 0.3 * length:
            u = underside(c.x, c.y)
            if u is not None and b.z <= u + 0.08 * height and a.z < u - 0.05 * height:
                drop.add(k)  # struts, doors, links
    # the cockpit behind the glazing (seats, pilots, panels): inside the
    # canopy, the biggest piece of glass and the glass touching its box
    # (not the lamps out on the wings, also glass)
    panes = [p for p in info if p[3]]
    if panes:
        main = max(panes, key=lambda p: p[4])
        ga, gb = main[1].copy(), main[2].copy()
        for p in panes:
            if all(p[1][i] <= gb[i] + 0.3 and p[2][i] >= ga[i] - 0.3 for i in range(3)):
                ga = Vector(map(min, ga, p[1]))
                gb = Vector(map(max, gb, p[2]))
        for k, (comp, a, b, glass, n) in enumerate(info):
            inside = all(ga[i] - 0.02 <= a[i] and b[i] <= gb[i] + 0.02 for i in range(3))
            if inside and not glass and (b - a).length < 0.8 * (gb - ga).length:
                drop.add(k)
    gone = [f for k in drop for f in info[k][0]]
    bmesh.ops.delete(bm, geom=gone, context="FACES")
    loose = [v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm, geom=loose, context="VERTS")
    print(f"{name}: dropped {len(drop)} of {len(info)} pieces ({len(gone)} faces); {len(wheels)} wheels")


# ---------------------------------------------------------------- variants


def pieces(bm):
    """Islands with their vertices and boxes."""
    bm.verts.index_update()
    bm.faces.index_update()
    out = []
    for comp in islands(bm):
        vs = list({v for f in comp for v in f.verts})
        a, b = box(vs)
        out.append((comp, vs, a, b))
    return out


def sweep_wings(bm, name, source):
    """Turn the outer wing panels about their pivots until the span over
    the length matches the original game's model `name`."""
    cfg = WINGS[source]
    v, _ = srf.load(os.path.join(ASSETS, f"{name}.txt"))
    olo, ohi = srf.bounds(v)
    target = (ohi[0] - olo[0]) / (ohi[2] - olo[2])
    lo, hi = box(bm.verts)
    length = hi.y - lo.y
    z0, z1 = cfg["z"]
    px = cfg["pivot_x"]
    for side in (1, -1):
        panel = [vs for comp, vs, a, b in pieces(bm)
                 if (a.x if side > 0 else -b.x) >= px - 0.15 and z0 <= (a.z + b.z) / 2 <= z1]
        verts = list({v for vs in panel for v in vs})
        if not verts:
            raise RuntimeError(f"{name}: no wing panels")
        xmin = min(abs(v.co.x) for v in verts)
        root = [v.co for v in verts if abs(v.co.x) < xmin + 0.4]
        pivot = Vector((sum(c.x for c in root) / len(root), sum(c.y for c in root) / len(root), 0.0))
        orig = [v.co.copy() for v in verts]

        def turned(deg):
            # aft sweep: the right wing's tip from +x towards +y (nose -y)
            m = Matrix.Rotation(math.radians(deg) * side, 4, "Z")
            return [m @ (c - pivot) + pivot for c in orig]

        def score(deg):
            half = max(abs(c.x) for c in turned(deg))
            return abs(half / length - target / 2) + 0.0004 * abs(deg)

        best = min((d * 0.5 for d in range(-180, 181)), key=score)
        for vtx, c in zip(verts, turned(best)):
            vtx.co = c
        if side > 0:
            print(f"{name}: wings turned {best:+.1f} deg about x {pivot.x:.2f} y {pivot.y:.2f} "
                  f"({len(panel)} pieces) for span/length {target:.3f}")


def close_canopy(bm, name, hinge):
    """A canopy modelled open: turn it (glazing and frame) about its hinge
    until it lies level, as it does closed.  "Level" is the long axis of
    the glazing seen from the side (its principal direction in y, z)."""
    glass_layer = bm.faces.layers.int["glass"]
    ps = pieces(bm)
    glass = [p for p in ps if sum(f[glass_layer] for f in p[0]) > 0.5 * len(p[0])]
    main = max(glass, key=lambda p: len(p[0]))
    lo, hi = box(bm.verts)
    length = hi.y - lo.y
    ga, gb = main[2] - Vector((0.05,) * 3), main[3] + Vector((0.05,) * 3)
    fixed = [p for p in ps if (p[3] - p[2]).length > 0.25 * length or (p in glass and p is not main)]
    # the canopy and everything on it (frame, struts, the cap): pieces
    # overlapping its box, not the skin or the windscreen
    moving = [p for p in ps if p not in fixed and all(p[2][i] <= gb[i] and p[3][i] >= ga[i] for i in range(3))]
    verts = list({v for p in moving for v in p[1]})
    pts = [v.co.copy() for v in main[1]]
    my = sum(c.y for c in pts) / len(pts)
    mz = sum(c.z for c in pts) / len(pts)
    syy = sum((c.y - my) ** 2 for c in pts)
    szz = sum((c.z - mz) ** 2 for c in pts)
    syz = sum((c.y - my) * (c.z - mz) for c in pts)
    tilt = 0.5 * math.atan2(2 * syz, syy - szz)  # the long axis above +y
    a, b = main[2], main[3]
    end = [c for c in pts if (c.y < a.y + 0.15 if hinge == "front" else c.y > b.y - 0.15)]
    h = min(end, key=lambda c: c.z)
    m = Matrix.Rotation(-tilt, 4, "X")
    for v in verts:
        v.co = m @ (v.co - h) + h
    # down onto the sills (the skin's top just beside the glazing) and up
    # against the windscreen
    skin = [f for p in fixed if p not in glass for f in p[0]]
    bm.verts.index_update()
    tree = BVHTree.FromPolygons([v.co.copy() for v in bm.verts], [[v.index for v in f.verts] for f in skin])
    a, b = box(main[1])
    sills = []
    for t in (0.3, 0.5, 0.7):
        y = a.y + (b.y - a.y) * t
        for x in (a.x - 0.06, b.x + 0.06):
            hit = tree.ray_cast(Vector((x, y, hi.z + 5)), Vector((0, 0, -1)))
            if hit[0] is not None:
                sills.append(hit[0].z)
    dz = (max(sills) - a.z) if sills else 0.0
    dy = 0.0
    shields = [p for p in glass if p is not main and p[3].y < a.y + 0.3 and p[3].y > a.y - 1.5 and len(p[0]) > 50]
    if shields:
        dy = max(p[3].y for p in shields) - 0.05 - a.y
    for v in verts:
        v.co.z += dz
        v.co.y += dy
    # what the open canopy uncovered and now pokes out behind it (seat
    # tops, the opening strut): small pieces standing above the sills
    a, b = box(main[1])
    sill = max(sills) if sills else a.z
    poke = [p for p in ps if p not in fixed and p not in moving and (p[3] - p[2]).length < 0.9
            and a.x - 0.05 <= p[2].x and p[3].x <= b.x + 0.05 and a.y - 0.1 <= p[2].y and p[3].y <= b.y + 0.9
            and p[3].z > sill + 0.05]
    bmesh.ops.delete(bm, geom=list({f for p in poke for f in p[0]}), context="FACES")
    print(f"{name}: canopy closed {math.degrees(-tilt):+.0f} deg about its {hinge} hinge, moved {dy:+.2f} y {dz:+.2f} z "
          f"({len(moving)} pieces; {len(poke)} dropped behind it)")


# the nozzles `gpu::glow::features` finds on the originals that have no
# bright nozzle faces (x, y, z, radius in the original's frame)
UNLIT_NOZZLES = {
    "A6": [(0.0, 0.0, -3.2, 0.40)],
    "EA6B": [(0.0, 0.05, -3.2, 0.41)],
    "AV8B": [(0.0, 0.425, -7.448, 0.36)],
    "F117A": [(0.0, 0.0, -9.046, 0.49)],
}
# where that nozzle is inside the fuselage (the real exhausts are on its
# sides): the flames stay where the original has them
BURIED = {"A6", "EA6B"}
# the glowing back of a nozzle's throat (as `jets.py` paints it)
THROAT = (210, 72, 36)


def original(verts, name):
    """The original model `name` fitted onto these vertices' box (as the
    importer fits the new model onto the original's): its vertices here,
    and its polygons as `srf.load` gives them."""
    v, polys = srf.load(os.path.join(ASSETS, f"{name}.txt"))
    # original: x, y up, z forward -> here -x, y (nose -y), z up
    ov = [Vector((-x, -z, y)) for x, y, z in v]
    lo, hi = box(verts)
    olo = Vector([min(p[i] for p in ov) for i in range(3)])
    ohi = Vector([max(p[i] for p in ov) for i in range(3)])
    k = max(hi - lo) / max(ohi - olo)
    here = lambda p: (p - (olo + ohi) / 2) * k + (lo + hi) / 2  # noqa: E731
    return [here(p) for p in ov], polys, lambda x, y, z, r: (here(Vector((-x, -z, y))), r * k)


def thickness(tree, c, lo, hi):
    """The skin's depth through c, top to bottom (0 where it has none)."""
    up = tree.ray_cast(Vector((c.x, c.y, lo.z - 1.0)), Vector((0, 0, 1)))
    down = tree.ray_cast(Vector((c.x, c.y, hi.z + 1.0)), Vector((0, 0, -1)))
    if up[0] is None or down[0] is None:
        return 0.0
    return max(0.0, down[0].z - up[0].z)


def throats(ob, name):
    """A glowing disc in each exhaust, where the original has its bright
    (`BRI`) rear-facing nozzle faces: the renderer puts the engine flames
    on them (`gpu::glow::exhausts` finds them the same way)."""
    me = ob.data
    bm = bmesh.new()
    bm.from_mesh(me)
    bm.faces.ensure_lookup_table()
    fitted, polys, place = original(bm.verts, name)
    lo, hi = box(bm.verts)
    length = hi.y - lo.y
    ymax = max(p.y for p in fitted)  # the original's tail (nose at -y)
    faces = []
    for vt, col, n, bri in polys:
        if not bri or len(vt) < 3 or sum(col) <= 120:
            continue
        pts = [fitted[i] for i in vt]
        nrm = Vector((-n[0], -n[2], n[1])) if n else None
        if nrm is None:
            e = Vector()
            for i in range(len(pts)):
                a, b = pts[i], pts[(i + 1) % len(pts)]
                e += Vector(((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y)))
            ny = abs(e.normalized().y)
        else:
            ny = nrm.y
        if ny > 0.8 and all(q.y > ymax - 0.4 * length for q in pts):
            faces.append((pts, col))
    # faces sharing a vertex are one nozzle
    group = list(range(len(faces)))
    for i in range(len(faces)):
        for j in range(i):
            if any((a - b).length < 1e-3 * length for a in faces[i][0] for b in faces[j][0]):
                gi, gj = group[i], group[j]
                group = [gj if g == gi else g for g in group]
    skin = BVHTree.FromBMesh(bm)
    layers = {k: bm.faces.layers.float[k] for k in "rgb"}
    glass = bm.faces.layers.int["glass"]
    glow = bm.faces.layers.int.get("glow") or bm.faces.layers.int.new("glow")
    discs = []
    for gid in sorted(set(group)):
        mine = [faces[k] for k in range(len(faces)) if group[k] == gid]
        pts = [q for f in mine for q in f[0]]
        x0, x1 = min(q.x for q in pts), max(q.x for q in pts)
        z0, z1 = min(q.z for q in pts), max(q.z for q in pts)
        c = Vector(((x0 + x1) / 2, sum(q.y for q in pts) / len(pts), (z0 + z1) / 2))
        r = max(0.012 * length, 0.5 * max(x1 - x0, z1 - z0))
        discs.append((c, r, [sum(f[1][i] for f in mine) / len(mine) for i in range(3)]))
    # (no bright faces: where the renderer finds the original's nozzles)
    for x, y, z, r in [] if discs else UNLIT_NOZZLES.get(name, []):
        c, r = place(x, y, z, r)
        discs.append((c, r, THROAT))
    # the new model's own exhausts: the dark, rear-facing insides of its
    # pipes (each connected patch one pipe), paired in order across the
    # span with the original's nozzles
    span = hi.x - lo.x
    shades = sorted(sum(f[layers[ch]] for ch in "rgb") for f in bm.faces)
    limit = max(180, 0.6 * shades[len(shades) // 2])
    # (behind the front of the original's nozzles: the Tu-160's end mid-way)
    back = min([hi.y - 0.3 * length] + [c.y - 0.15 * length for c, r, col in discs])
    rear = {f for f in bm.faces
            if f.normal.y > 0.6 and sum(f[layers[ch]] for ch in "rgb") <= limit
            and f.calc_center_median().y > back}
    pipes = []
    seen = set()
    for f0 in rear:
        if f0 in seen:
            continue
        stack, comp = [f0], []
        seen.add(f0)
        while stack:
            f = stack.pop()
            comp.append(f)
            for v in f.verts:
                for g in v.link_faces:
                    if g in rear and g not in seen:
                        seen.add(g)
                        stack.append(g)
        pipes.append(comp)

    def pipe(comp):
        areas = [f.calc_area() for f in comp]
        tot = sum(areas)
        cen = sum((f.calc_center_median() * w for f, w in zip(comp, areas)), Vector()) / tot
        xs = [v.co.x for f in comp for v in f.verts]
        zs = [v.co.z for f in comp for v in f.verts]
        r = min(0.5 * min(max(xs) - min(xs), max(zs) - min(zs)), 1.5 * math.sqrt(tot / math.pi))
        # its exit: the rearmost dark face around it (the lip, not the cone)
        y0 = max([m.y for m in (f.calc_center_median() for f in rear) if math.hypot(m.x - cen.x, m.z - cen.z) < r]
                 + [max(f.calc_center_median().y for f in comp)])
        return cen, y0, r, tot

    def centre(comp):
        return sum((f.calc_center_median() for f in comp), Vector()) / len(comp)

    def split(comp, n):
        """A patch holding n pipes side by side: by k-means across the span."""
        xs = sorted(f.calc_center_median().x for f in comp)
        means = [xs[int((i + 0.5) * len(xs) / n)] for i in range(n)]
        for _ in range(20):
            parts = [[] for _ in range(n)]
            for f in comp:
                x = f.calc_center_median().x
                parts[min(range(n), key=lambda i: abs(x - means[i]))].append(f)
            means = [sum(f.calc_center_median().x for f in q) / len(q) if q else means[i] for i, q in enumerate(parts)]
        return [q for q in parts if q]

    side = lambda x: 0 if abs(x) < 0.04 * span else (1 if x > 0 else -1)  # noqa: E731
    found = {}
    for sd in (-1, 0, 1):
        mine = sorted((k for k, d in enumerate(discs) if side(d[0].x) == sd), key=lambda k: abs(discs[k][0].x))
        # (the original's nozzle buried in its fuselage stays there)
        if not mine or name in BURIED:
            continue
        reach = max(4 * max(discs[k][1] for k in mine), 0.08 * span)
        near = [c for c in pipes if side(centre(c).x) == sd
                and any(abs(centre(c).x - discs[k][0].x) < reach and abs(centre(c).z - discs[k][0].z) < reach
                        for k in mine)]
        near.sort(key=lambda c: -sum(f.calc_area() for f in c))
        if near and len(near) < len(mine):
            near = split(near[0], len(mine) - len(near) + 1) + near[1:]
        cands = [pipe(c) for c in near]
        cands = [p for p in cands if p[2] > 0.2 * discs[mine[0]][1]]
        cands = sorted(sorted(cands, key=lambda p: -p[3])[:len(mine)], key=lambda p: abs(p[0].x))
        if len(cands) == len(mine):
            found.update(zip(mine, cands))
    made = []
    how = []
    for k, (c, r, col) in enumerate(discs):
        if k in found:
            cen, y0, r, _ = found[k]
            r = max(0.012 * length, r)
            c = Vector((cen.x, y0 + 0.02 * r, cen.z))
            how.append("pipe")
        else:
            # no pipe of its own (a Harrier's swivelling nozzles, the
            # Nighthawk's slot, a nozzle inside the original's fuselage):
            # the flame where the original has it, and the disc out of
            # sight, just inside the skin
            hit = skin.ray_cast(Vector((c.x, hi.y + 1.0, c.z)), Vector((0, -1, 0)))
            if hit[0] is not None and abs(hit[0].y - c.y) < 0.12 * length:
                c.y = hit[0].y - 0.5 * r
                r = max(0.004 * length, min(r, 0.5 * thickness(skin, c, lo, hi)))
                how.append("skin")
            else:
                up = skin.ray_cast(Vector((c.x, c.y, lo.z - 1.0)), Vector((0, 0, 1)))
                down = skin.ray_cast(Vector((c.x, c.y, hi.z + 1.0)), Vector((0, 0, -1)))
                if up[0] is not None and down[0] is not None and up[0].z < down[0].z:
                    c.z = (up[0].z + down[0].z) / 2
                    r = max(0.004 * length, min(r, 0.4 * (down[0].z - up[0].z)))
                how.append("inside")
        ring = [bm.verts.new(c + Vector((math.cos(a) * r * 0.85, 0, math.sin(a) * r * 0.85)))
                for a in (2 * math.pi * k / 16 for k in range(16))]
        f = bm.faces.new(ring)
        f.normal_update()
        if f.normal.y < 0:
            f.normal_flip()
        for i, ch in enumerate("rgb"):
            f[layers[ch]] = col[i]
        f[glass] = 0
        f[glow] = 1
        made.append(c)
    bm.to_mesh(me)
    bm.free()
    print(f"{name}: {len(made)} glowing throats at "
          + ", ".join(f"({c.x:+.2f} {c.y:.2f} {c.z:+.2f}, {h})" for c, h in zip(made, how)))


def repaint(bm, livery):
    """Each face takes the colour of the original model's polygon it lies
    on (seen from outside along the face normal)."""
    fitted, polys, _ = original(bm.verts, livery)
    lo, hi = box(bm.verts)
    faces, cols, nrms = [], [], []
    for vt, col, n, _bri in polys:
        if len(vt) >= 3:
            faces.append(vt)
            cols.append(col)
            nrms.append(Vector((-n[0], -n[2], n[1])) if n else None)
    tree = BVHTree.FromPolygons(fitted, faces, all_triangles=False)
    col_layers = [bm.faces.layers.float[k] for k in ("r", "g", "b")]
    glass_layer = bm.faces.layers.int["glass"]
    size = max(hi - lo)
    painted = {}
    for f in bm.faces:
        # (near-black paint stays, as do the dark insides of the exhausts)
        shade = sum(f[l] for l in col_layers)
        c = f.calc_center_median()
        if f[glass_layer] or shade <= 110 or (shade <= 180 and f.normal.y > 0.6 and c.y > hi.y - 0.3 * size):
            continue
        n = f.normal
        # the nearest of the original's polygons that faces this way (a
        # thin fin or wing finds its own side)
        best = None
        for r in (0.03, 0.08, 0.2):
            near = tree.find_nearest_range(c, r * size) or []
            near = [h for h in near if h[2] is not None and (nrms[h[2]] is None or nrms[h[2]].dot(n) > 0.25)]
            if near:
                d0 = min(h[3] for h in near)
                # of coplanar ones the later (a marking drawn over the skin)
                best = max(h[2] for h in near if h[3] < d0 + 1e-3 * size)
                break
        if best is None:
            best = tree.find_nearest(c)[2]
        if best is None:
            continue
        rgb = cols[best]
        if rgb[2] > 0.7 * 255 and max(rgb[0], rgb[1]) < 0.12 * 255:
            # livery in the canopy blue: keep it paint
            rgb = (max(rgb[0], 33), max(rgb[1], 33), rgb[2])
        painted[f] = rgb
    despeckle(painted)
    for f, rgb in painted.items():
        for i in range(3):
            f[col_layers[i]] = float(rgb[i])


def despeckle(painted, passes=3):
    """Majority filter over edge neighbours: no stray faces of one colour
    in a field of another."""
    for _ in range(passes):
        nxt = {}
        for f, rgb in painted.items():
            votes = {}
            for e in f.edges:
                for g in e.link_faces:
                    if g is not f and g in painted:
                        votes[painted[g]] = votes.get(painted[g], 0) + e.calc_length()
            if not votes:
                continue
            top, w = max(votes.items(), key=lambda t: t[1])
            if top != rgb and w > 0.6 * sum(votes.values()):
                nxt[f] = top
        painted.update(nxt)


# ---------------------------------------------------------------- writing


def decimate(bm, name):
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    ob = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(ob)
    bpy.context.view_layer.objects.active = ob
    tris = sum(len(p.vertices) - 2 for p in me.polygons)
    ratio = min(1.0, TARGET / max(tris, 1))
    for _ in range(6):
        if ratio >= 1.0:
            break
        mod = ob.modifiers.new("decimate", "DECIMATE")
        mod.decimate_type = "COLLAPSE"
        mod.ratio = ratio
        mod.use_collapse_triangulate = True
        dg = bpy.context.evaluated_depsgraph_get()
        ev = ob.evaluated_get(dg)
        n = sum(len(p.vertices) - 2 for p in ev.data.polygons)
        if n <= TARGET:
            bpy.ops.object.modifier_apply(modifier=mod.name)
            break
        ob.modifiers.remove(mod)
        ratio *= TARGET / n * 0.98
    return ob


def finish(ob, name, out_dir):
    me = ob.data
    r = me.attributes["r"].data
    g = me.attributes["g"].data
    b = me.attributes["b"].data
    gl = me.attributes["glass"].data
    glow = me.attributes["glow"].data if "glow" in me.attributes else None
    slots = {}
    mats = []
    for k, poly in enumerate(me.polygons):
        if gl[k].value:
            rgb = GLASS
        else:
            # to the importer's 5 bits per channel (the middle of each step)
            rgb = tuple(min(31, int(max(0.0, c.value) * 31 / 255 + 0.5)) * 255 // 31 for c in (r[k], g[k], b[k]))
        lit = bool(glow and glow[k].value)
        key = (rgb, lit)
        if key not in slots:
            slots[key] = len(mats)
            m = bpy.data.materials.new(f"{name}_{rgb[0]:02x}{rgb[1]:02x}{rgb[2]:02x}{'_glow' if lit else ''}")
            rgba = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]), 1.0)
            m.diffuse_color = rgba
            if not m.node_tree:
                m.use_nodes = True
            bsdf = m.node_tree.nodes.get("Principled BSDF")
            bsdf.inputs["Base Color"].default_value = rgba
            bsdf.inputs["Roughness"].default_value = 0.5
            if lit:
                bsdf.inputs["Emission Color"].default_value = rgba
                bsdf.inputs["Emission Strength"].default_value = 1.0
            mats.append(m)
            me.materials.append(m)
        poly.material_index = slots[key]
    for a in ("r", "g", "b", "glass", "glow"):
        if a in me.attributes:
            me.attributes.remove(me.attributes[a])
    me.shade_smooth()
    me.set_sharp_from_angle(angle=math.radians(32))
    tris = sum(len(p.vertices) - 2 for p in me.polygons)
    path = os.path.join(out_dir, f"{name}.glb")
    bpy.ops.export_scene.gltf(filepath=path, export_format="GLB", export_yup=True, export_apply=True,
                              export_normals=True, export_materials="EXPORT", use_selection=False)
    print(f"{name}: {tris} triangles, {len(mats)} colours -> {path}")


def build(name, src_dir, out_dir):
    source, opts = AIRCRAFT[name]
    bm = load(os.path.join(src_dir, f"{source}.glb"))
    orient(bm)
    if source in CANOPY:
        close_canopy(bm, name, CANOPY[source])
    clean(bm, name)
    if opts.get("wings"):
        sweep_wings(bm, name, source)
    if "livery" in opts:
        repaint(bm, opts["livery"])
    ob = decimate(bm, name)
    bm.free()
    throats(ob, name)
    finish(ob, name, out_dir)


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1 :]
    src_dir, out_dir = argv[0], argv[1]
    for name in argv[2:] or list(AIRCRAFT):
        build(name, src_dir, out_dir)
