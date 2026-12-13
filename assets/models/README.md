# Detailed aircraft

One `NAME.glb` per aircraft of the original (all but the hangar), made for
this project in Blender from lofted sections at real size:

- `F16.glb`, `F18.glb` and `SU27.glb` by
  [`tools/models/jets.py`](../../tools/models/jets.py):

      /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
          --python tools/models/jets.py -- assets/models [PREVIEW_DIR]

- the other 21 by [`tools/models/fleet.py`](../../tools/models/fleet.py),
  which reuses `jets.py`'s builder and paints each model with the
  original's livery:

      /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
          --python tools/models/fleet.py -- assets/models [PREVIEW_DIR] [NAMES...]

  The original `.SRF` (read by `tools/models/srf.py`) is fitted onto the
  new model.  The mesh is cut along the original's colour seams.  Each
  face then takes the colour of the original polygon seen along its
  normal, from outside: back faces are skipped, and the later of two
  coplanar polygons wins, as the original draws it.  A majority filter
  then removes stray faces.  Canopies, nozzles, intakes and missiles keep
  the shared paints.

(`PREVIEW_DIR` also renders top, side, front and perspective views.)
The GPU renderer uses them in place of the original models
(`r_detailmodels`).  Each is fitted onto the original's bounding box by
the glTF importer (`src/engine/model.rs`), and imported only once an
aircraft on show uses it.  Per-face paint comes from the materials' base
colours; canopies use the blue the renderer treats as glazing.  Keep each
model under `engine::model::MAX_TRIANGLES` (12000).
