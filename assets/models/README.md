# Detailed aircraft

One `NAME.glb` per aircraft of the original (all but the hangar).  The
GPU renderer uses them in place of the original models
(`r_detailmodels`).  Each is fitted onto the original's bounding box by
the glTF importer (`src/engine/model.rs`), and imported only once an
aircraft on show uses it.  Per-face paint comes from the materials' base
colours; canopies use the blue the renderer treats as glazing.  Keep each
model under `engine::model::MAX_TRIANGLES` (12000).

## From public-domain models (20)

Converted from models by [mgg8 on Sketchfab](https://sketchfab.com/mgg8),
released under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)
(public domain; attribution is optional, and the author asks for a link to
[airmuseums.co.uk](https://airmuseums.co.uk)):

| Files | Source |
|---|---|
| A6 | [Grumman A-6E Intruder — 158794](https://sketchfab.com/3d-models/grumman-a-6e-intruder-158794-09c7fcf23a234901947bacd24e8335fc) |
| AV8B | [McDonnell Douglas AV-8B Harrier II — 163864](https://sketchfab.com/3d-models/mcdonnell-douglas-av-8b-harrier-ii-163864-b3c9e80684964b9bb4bd77f98e521a8c) |
| EA6B | [Grumman EA-6B Prowler — 163046](https://sketchfab.com/3d-models/grumman-ea-6b-prowler-163046-bcd4d74536724f93ab8cc906ff19ebf9) |
| F117A | [Lockheed F-117A Nighthawk — 79-10781](https://sketchfab.com/3d-models/lockheed-f-117a-nighthawk-79-10781-d2f70e9a286f483da928178f45e9eb27) |
| F14SPRD, F14SWBK | [Grumman F-14 Tomcat — 161159](https://sketchfab.com/3d-models/grumman-f-14-tomcat-161159-03f4326745d048e6961390af1e1953be) |
| F15 | [F-15A Eagle — USAF 76-0020, Duxford](https://sketchfab.com/3d-models/f-15a-eagle-usaf-76-0020-duxford-524f9394057e46ec8424d4a356f794b7) |
| F16, THUNDER | [General Dynamics F-16C Fighting Falcon — 01-7052](https://sketchfab.com/3d-models/general-dynamics-f-16c-fighting-falcon-01-7052-428df58bfd654a3190f6f620d2f7913f) |
| F18, ANGELS | [McDonnell Douglas F/A-18 Hornet — 163439](https://sketchfab.com/3d-models/mcdonnell-douglas-fa-18-hornet-163439-79f3166d15d44814b1727fb5a285ae1f) |
| F86BLUE | [F-86 / Canadair Sabre F.4 — RAF XB812](https://sketchfab.com/3d-models/f-86-canadair-sabre-f4-raf-xb812-41576107cefd4ab2992be47d4d848428) |
| MIG21 | [Mikoyan-Gurevich MiG-21PF Fishbed](https://sketchfab.com/3d-models/mikoyan-gurevich-mig-21pf-fishbed-e23e79075b9e41c3badd18bf43dc15c7) |
| MIG23SPD, MIG23WBK | [Mikoyan-Gurevich MiG-23ML Flogger](https://sketchfab.com/3d-models/mikoyan-gurevich-mig-23ml-flogger-973b9b90c3ff4d88a8e39d2d12a4aee4) |
| MRG2000 | [Dassault Mirage 2000C — 5-NR](https://sketchfab.com/3d-models/dassault-mirage-2000c-5-nr-b4a64749d0eb4b90a492ea2f1e101d36) |
| SU27 | [Sukhoi Su-27P1M — 58 blue](https://sketchfab.com/3d-models/sukhoi-su-27p1m-58-blue-50ced2045d794dd394f7982983ffdb73) |
| TU160SPD, TU160WBK | [Tupolev Tu-160 ‘Blackjack’ — RF-94113](https://sketchfab.com/3d-models/tupolev-tu-160-blackjack-rf-94113-3b88d49008f84bacb6436b632dc8a738) |
| VIGGEN | [Saab AJSH 37 Viggen — 37918](https://sketchfab.com/3d-models/saab-ajsh-37-viggen-37918-1243d5ba74d3493888fbcf12312d7127) |

To rebuild them, download the sources (this needs a Sketchfab API token,
which must never be committed), then convert them in Blender:

    SKETCHFAB_TOKEN=... python3 -I tools/models/fetch_cc0.py SRC_DIR
    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        --python tools/models/cc0.py -- SRC_DIR assets/models [NAMES...]

[`tools/models/cc0.py`](../../tools/models/cc0.py) does the following:

- bakes each texture into per-face colours;
- turns the nose to the importer's axis;
- removes the landing gear (the engine adds its own wheels on the ground),
  the cockpit interior, red intake covers and specks;
- closes open canopies;
- turns swing wings to each original variant's sweep (F-14, MiG-23, Tu-160);
- repaints the display teams (Thunderbirds, Blue Angels, the blue F-86)
  from the original model's livery;
- decimates each model to about 11,400 triangles.

## Built in Blender (4)

`F1`, `T2BLUE`, `T4BLUE` and `T400` have no free model.  They are lofted
from sections at real size by [`tools/models/fleet.py`](../../tools/models/fleet.py),
using the builder in [`tools/models/jets.py`](../../tools/models/jets.py),
and painted with the original's livery:

    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        --python tools/models/fleet.py -- assets/models [PREVIEW_DIR] [NAMES...]

The original `.SRF` (read by `tools/models/srf.py`) is fitted onto the
new model.  The mesh is cut along the original's colour seams.  Each
face then takes the colour of the original polygon seen along its
normal, from outside: back faces are skipped, and the later of two
coplanar polygons wins, as the original draws it.  A majority filter
then removes stray faces.  `PREVIEW_DIR` also renders top, side, front
and perspective views.  `fleet.py` still has the lofted versions of the
other 20 (name them to build them).  Running `jets.py` on its own
rebuilds its lofted F16, F18 and SU27, which would replace the converted
models.
