# Detailed aircraft

`F16.glb`, `F18.glb` and `SU27.glb` are original models made for this
project by [`tools/models/jets.py`](../../tools/models/jets.py), which
builds them in Blender from lofted sections at real size:

    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        --python tools/models/jets.py -- assets/models [PREVIEW_DIR]

(`PREVIEW_DIR` also renders top, side, front and perspective views.)
The GPU renderer uses them in place of the original F-16, F/A-18 and Su-27
(`r_detailmodels`); each is fitted onto the original's bounding box by the
glTF importer (`src/engine/model.rs`).  Per-face paint comes from the
materials' base colours; the canopy uses the blue the renderer treats as
glazing.  Keep each under `engine::model::MAX_TRIANGLES` (12000).
