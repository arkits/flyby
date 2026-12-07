# FLYBY2 WebGPU Port — Validation Report

## Overview

This report reflects the current checked-out tree in `/Users/archit/Dev/flyby`
as audited on 2026-03-22 against:

- `FLYBY2/flyby2/FLYBY.C`
- `FLYBY2/flyby2/ASMOKE.C`
- `FLYBY2/impulse/src/ifield.c`
- `FLYBY2/impulse/src/i2dpict.c`
- `FLYBY2/impulse/src/iterrain.c`
- `FLYBY2/impulse/src/i3dg.c`

Verification performed in this audit:

- `bun run build`
- `bun run capture:parity -- 'http://127.0.0.1:4174/?seed=1&scenario=runway&map=airport' /tmp/flyby-airport.png`
- `bun run capture:parity -- 'http://127.0.0.1:4174/?seed=1&scenario=runway&map=airport-improved' /tmp/flyby-airport-improved.png`

**Update (2026-07-10):** `capture:parity` now defaults to the deterministic
raw-airport scripted path (`app=scriptedFlyby`, `seed=1`, `scenario=runway`,
`map=airport`, `captureTime=2`). `captureTime` advances by fixed simulation
slices and pauses at the exact requested time, removing wall-clock scheduling
from the captured state. The command rejects the launcher, a visible runtime
fault, a page that never publishes `window.__flybyCapture`, or capture metadata
that does not match the requested time. The verification loop and immediate
plan now treat the already-shipped raw-airport mode as the baseline rather than
an open task.

Verification on 2026-07-10 ran the default-equivalent URL twice against the
production preview with zero post-ready delay. Both runs reported
`simulationTime=1.9999999999999998`, `paused=true`, and produced byte-identical
1280×720 PNGs (SHA-256
`2186734664bbf6a385e005b3a056c7d9496bbbdda97b75a35adf027dd2190565`). A
bare-root URL reached the launcher, exited non-zero, and wrote no PNG.

The expanded 2026-07-10 matrix then captured 12 asserted cases: all six
maneuver programs, the signal-board scenario, `flyby2_s`, and ribbon, wire,
trail, and solid smoke. Every frame reached its intended primitive at its exact
requested simulation time with the raw airport, seed 1, and F-16. Visual review
confirmed that the aircraft remained framed in every maneuver; the raw runway,
hangars, tower, terrain, and signal boards remained readable where the selected
camera angle exposed them; and all four smoke modes produced distinct expected
geometry without hiding the aircraft. The figure-eight frame includes large
near-camera ribbon segments and remains a priority for comparison with an
original executable capture rather than being declared visually equivalent.

The matrix also audits `FLYBY2/flyby2_s/FLYBY2_S.INF` directly. Field basename,
altitude 120, ribbon-smoke default, ordered 22-aircraft inventory, and browser
asset presence all passed. At the shared straight/time-5 baseline, `flyby2` and
`flyby2_s` produced the same SHA-256, as expected from those shared defaults.
These results establish deterministic browser baselines and structural/source
agreement; they do not substitute for original-executable pixel comparison.

After adding the finite-LOD case and paused-state smoke cache, the final matrix
contains 13 cases. Two complete independent runs produced matching SHA-256s for
all 13 PNG pairs. The LOD case reported two total chunks and one visible chunk;
the dedicated paused smoke observation reported one geometry build and 137
reuses over 500 ms.

**Update (2026-07-05):** the "rendering & sim improvements" branch (base
commit `7606502`) landed nine tasks: frame-uniform template reuse, smoke/vapor
staging-array reuse, runtime LOD restoration, game-HUD DOM patching,
draw-per-accepted-slice cadence, pure-function physics extraction,
body-rate attitude integration, touchdown/crash classification, and
multi-actor `GameRuntime` snapshots. This audit re-verifies the affected
areas with fresh deterministic captures (playwright chromium headless,
`seed=1&scenario=runway&map=airport`, and `app=scriptedFlyby` /
`app=freeflight` / `app=drive`) taken on 2026-07-05. Findings 4 and 5 below
were already resolved in-tree before this branch started; this update moves
them to a "Resolved" note and folds the branch's own changes into the
findings, parity matrix, and performance sections below. Captures were not
re-run for `airport-improved` or `airport-night` after the LOD change because
their scene assets contain no finite LOD entries. Finding 13 now separately
exercises the path with an isolated finite-LOD fixture.

## Executive Summary

### Strongest Areas

- the six maneuver programs still mirror `FLYBY.C`
- SRF, FLD, PC2, and TER parsing are structurally close to the original code
- recursive field traversal, terrain elevation, region lookup, and coarse SRF
  collision helpers are in place
- runtime `LOD` distance-culling (`BiCheckLod`) is structurally restored and
  capture-verified with an isolated finite-LOD validation field (Finding 13)
- PC2 overlay vs PLT inserted-scene separation now matches `ifield.c`
- raw and improved airport runway captures now show the authored white PC2
  centerline and threshold markings again
- smoke traversal order in `src/smoke.ts` matches the local `ASMOKE.C`
- static field geometry is now uploaded once and reused across frames
- dynamic aircraft / simulator actors now draw from prebuilt GPU SRF buffers
  with per-actor model matrices
- the browser support-ground ring now reuses its GPU buffer while the camera
  remains inside the same snapped 120-unit cell
- browser-only `freeFlight` and `drive` modes now sit on a separate fixed-step
  runtime instead of mutating the scripted flyby loop

### Current Blockers

- draw cadence now matches the original per-slice draw-then-advance order
  (Task 5 / Finding 9), but a single RAF can still only present one frame, so
  the "only the last draw in an overloaded RAF is visible" residual remains
- smoke / vapor geometry is rebuilt for changed simulation/camera states, but
  identical paused-state frames now reuse the previous generated geometry
- broader runtime performance work remains for per-object bounds/frustum
  rejection before static GPU chunk submission; static CPU tessellation is
  already upload-time only
- the new browser vehicle modes are useful foundations, but they are adaptation
  work and should not be mistaken for parity evidence
- the ground/sky browser adaptation track and coarse SRF bounding-box
  collision remain open, unchanged by this branch

### Browser Runtime Note

- bootstrap/runtime failures now surface through an in-app fault overlay with
  diagnostics and reload actions, which is useful browser adaptation work but
  not part of the original executable's behavior

### Bottom Line

The code compiles, the raw-airport path is restored in source, and fresh runway
captures now show the missing PC2 markings again. Parity still cannot be signed
off yet; the next milestone is broadening honest raw captures and removing the
biggest runtime bottlenecks, not adding more visual flourish to the current
default mode.

**Update (2026-07-05):** per-frame uniform rebuilds are gone (Task 1), the
draw cadence now matches the original per-slice order modulo the
single-frame-presentation residual (Task 5), and runtime LOD culling is
structurally restored and capture-verified with finite validation data. None
of this changes the bottom line above: the ground/sky browser adaptation
track, coarse SRF collision, and the presentation residual all remain open
work, and none of the new simulator-track features (crash/recovery,
multi-actor snapshots, body-rate attitude) are parity claims — they are
browser-only gameplay adaptation, tracked separately in
`spec/11-simulator-plan.md`.

## Build Audit

`bun run build` passes on the current tree.

That confirms the environment/shader refactor is integrated, but it does not
resolve the main open questions:

- the browser lighting/sky path is still an adaptation, not a parity tier
- the largest remaining risks are runtime correctness and raw-vs-enhanced mode separation

## Browser Sandbox Modes

The checked-out tree now includes two browser-only gameplay modes:

- `?app=freeflight`
- `?app=drive`

These share the asset loaders, renderer, and field runtime helpers, but they
run on a separate fixed-step simulation/camera/input stack. They are useful for
turning the port into a vehicle-sim foundation; they are not part of the
original screensaver contract.

The gameplay path now also has the first explicit simulator-oriented runtime
seams:

- gameplay boot now enters through `src/sim/runtime.ts`
- simulator input lives under `src/sim/input.ts`
- vehicle definitions are owned by `src/sim/vehicle-registry.ts`
- camera, HUD, and spawn logic have dedicated simulator modules

The current browser simulator path is still early, but it is no longer just one
hardcoded airborne sandbox. It now supports:

- explicit spawn presets via `?spawn=airborne|runway|approach`
- small-fleet aircraft selection via `?aircraft=<index>`
- runway-region extraction from `airport.fld` `RGN "RW"` entries
- HUD runway telemetry for centerline offset, threshold distance, and heading alignment

**Simulator completion update (2026-07-10):** the gameplay track now includes
scenario phase progression and landing grades, aircraft configuration controls
with aerodynamic effects, bounded replay/event recording, player smoke and
airshow scoring hooks, F-18/Su-27 traffic alongside the selected player, and
combat extension contracts without combat gameplay. Live WebGPU verification
confirmed the runway-start F-16, configuration HUD, and gear/flaps/smoke/camera
controls with no console errors. Automated coverage increased to 209 tests.

**Rendering-track completion update (2026-07-10):** explicit
`parity|balanced|max` quality and `clear|haze|overcast` weather presets now
control atmosphere, cloud/shadow intensity, and internal render scale. Parity
captures explicitly request `quality=parity`, preventing showcase settings from
silently entering regression evidence. Quality/preset coverage raises the full
automated suite to 211 tests.

Scripted flyby mode now also exposes browser-only debug camera selectors
(`Director`, `Third Person`, `Top Down Follow`, `Top Down Static`) in the
debug HUD. The default `Director` path remains the only parity target for
`FLYBY.C` camera claims.

## Runtime Capture Notes

Source audit and fresh browser captures confirm two important scene-state
facts:

- `?map=airport` currently reports `Field loaded: 4 SRF, 2 PC2, 1 TER`
- `?map=airport-improved` currently reports `Field loaded: 22 SRF, 3 PC2, 1 TER`

By contrast, the checked-in `public/data/airport.fld` text asset contains only:

- 4 `SRF`
- 2 `PC2`
- 2 `PLT`
- 1 `TER`

The raw default airport now matches the checked-in `airport.fld` asset counts,
while `airport-improved` remains the explicit browser-enhanced variant.

The new deterministic runway captures also confirm that the white PC2 centerline
and threshold bars are visible again on both airport variants after restoring
source-faithful overlay painter ordering.

The enhanced airport variants now also treat the tiny `sample.ter` mesh as
runtime-only support data instead of a visible apron feature, and their
browser-authored road network has been tightened into perimeter/service access
roads rather than runway-crossing city blocks.

A 2026-07-05 capture pass also confirms `freeFlight` (`?app=freeflight&spawn=runway`)
and `drive` (`?app=drive`) still boot correctly after the Task 6-9 physics
extraction, body-rate attitude, crash classification, and multi-actor
`GameRuntime` changes: the F-16 spawns on the runway centerline with live HUD
runway telemetry populated, and drive mode shows a grounded vehicle with
suspension telemetry. This is a boot/regression smoke check, not a parity
capture — these modes remain browser-only adaptation per the "Browser
Sandbox Modes" section above.

The `?map=san-francisco` path is now explicitly routed through `downtown.fld`
with browser-authored San Francisco showcase geometry: sharper procedural
ground breakup, SF-style street/water overlays, and landmark stand-ins for the
Salesforce Tower, Transamerica Pyramid, Golden Gate Bridge, Coit Tower, and
the Ferry Building clock tower. That work is intentional browser adaptation,
not parity evidence.

## Parity Matrix

| Area                             | Original                                                                  | Current Port                                                                                                                                                                                                                                                                                                                                                                                                                                       | Status                                                             |
| -------------------------------- | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `flyby.inf` loading              | field, smoke mode, altitude, aircraft list                                | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| Maneuver scripts                 | straight, roll, loop, climb, eight, 360                                   | Ported structurally                                                                                                                                                                                                                                                                                                                                                                                                                                | Good                                                               |
| Motion constants                 | `100 units/sec`, original pitch/bank/turn rates                           | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Needs runtime validation                                           |
| Camera look-at                   | `BiVectorToHeadPitch` every frame                                         | Ported; debug HUD also exposes non-parity `Third Person`, `Top Down Follow`, and `Top Down Static` views                                                                                                                                                                                                                                                                                                                                           | Needs visual validation                                            |
| Fixed-step pacing                | `PassedTime()` waits for at least `0.02s` and each accepted step is drawn | Draws per accepted `0.02s` slice via `planFrameSteps` (draw-then-advance, matching `FlyByAhead`/`FlyByPitch`/`FlyByBank`/`FlyByTurn`), capped at 5/frame; deterministic capture on 2026-07-05 confirms single-step frames are visually identical to the pre-change capture and maneuver motion (~100 units/sec, `AHEAD`) progresses normally; only the last draw in an overloaded RAF is presented (residual adaptation, unchanged by this branch) | Partial parity (cadence order matches; presentation residual open) |
| Runtime LOD (`BiCheckLod`)       | per-object `lodDist` distance-culls geometry each frame                   | `partitionFieldForLod` splits each `Field` into an unlimited-LOD base plus per-object LOD chunks, distance-culled in `render()`; unit-tested and capture-verified with `lod-validation.fld` (2 chunks, 1 visible)                                                                                                                                                                                                                                  | Structural parity restored and exercised                           |
| SRF parser                       | vertices, faces, normals, twist, bbox                                     | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| FLD parser                       | `SRF`, `TER`, `PC2`, `PLT`, `RGN`, `FLD`, `LOD`                           | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| PC2 parser                       | `PST`, `PLL`, `LSQ`, `PLG`, `DST`                                         | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| Terrain parser                   | block mesh + side walls                                                   | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| Recursive field traversal        | nested `FLD` composition                                                  | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| `PC2` vs `PLT` draw path         | overlay vs inserted scene object, with painter-ordered PC2 map drawing    | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| Field runtime helpers            | region, elevation, SRF collision                                          | Implemented                                                                                                                                                                                                                                                                                                                                                                                                                                        | Partial parity                                                     |
| Smoke class / instance model     | Aurora-style data layout                                                  | Ported                                                                                                                                                                                                                                                                                                                                                                                                                                             | Good                                                               |
| Smoke traversal order            | backward stepping over tips in `ASMOKE.C`                                 | Matches local source                                                                                                                                                                                                                                                                                                                                                                                                                               | Good                                                               |
| Smoke color transition edge path | literal `ASMOKE.C` branch semantics                                       | Current code uses a safer browser interpretation                                                                                                                                                                                                                                                                                                                                                                                                   | Unvalidated edge case                                              |
| Raw default airport              | original `AIRPORT.FLD` layout and colors                                  | Default browser airport now uses raw asset counts                                                                                                                                                                                                                                                                                                                                                                                                  | Partial parity                                                     |
| Default lighting / ground-sky    | field colors + split horizon + eye-relative light                         | Environment descriptor, procedural sky, fog, and directional light                                                                                                                                                                                                                                                                                                                                                                                 | Browser adaptation                                                 |
| `flyby2_s` aircraft inventory    | `FLYBY2_S.INF` list                                                       | Source list now matches original 22-aircraft bundle                                                                                                                                                                                                                                                                                                                                                                                                | Good                                                               |
| Browser build                    | should compile cleanly                                                    | Verified with `bun run build`                                                                                                                                                                                                                                                                                                                                                                                                                      | Good                                                               |

## Source-Audited Findings

### 1. PC2 Overlay Painter Ordering Now Matches `BiOvwPc2`

`FLYBY2/impulse/src/i2dpict.c` draws PC2 map objects in order without writing
z-buffer depth, so later runway markings overwrite the base strip. The browser
renderer now mirrors that behavior for PC2 overlay triangles / lines / points.

Fresh deterministic runway captures show the previously missing white runway
paint on both `airport` and `airport-improved`, which makes the raw airport map
layout materially closer to the original data.

### 2. Dynamic Draw Uniforms and Smoke/Vapor Buffer Ownership Are Now Safe on Paper

The renderer now assigns each draw its own aligned uniform-buffer slot instead
of rewriting one shared uniform block throughout the frame, and smoke lines /
vapor lines no longer alias the same dynamic vertex buffer before submission.

That removes two source-audited render-correctness hazards from the current
tree. Live browser recapture is still required to confirm the aircraft framing
is visually restored in practice.

### 3. Aircraft/Smoke Layering Now Matches `FLYBY.C` Again

The checked-in `FLYBY2/flyby2/FLYBY.C` inserts the aircraft before calling
`ArInsSmoke(...)` and `ArInsSmoke(...)` for vapor. `src/renderer.ts` now does
the same again.

That matters for realism: the aircraft writes depth first, then the smoke pass
uses depth testing to decide whether each ribbon or vapor segment belongs in
front of or behind the aircraft instead of forcing the aircraft to sit on top
of every smoke pass.

### Resolved Since Prior Audit (2026-07-05)

Findings 4 and 5 below describe the static-field / prebuilt-aircraft GPU
buffer work. That work was already complete in-tree before this branch
started (it predates commit `7606502`), but the Executive Summary,
Performance Audit, and "Missing or Divergent Behavior" sections of this
report had not been refreshed to match, so they still listed "per-frame
`buildFieldSceneGeometry`/`buildAircraftGeometry`" and "no persistent static
field mesh residency" as open problems. Those stale items have been removed
from the Performance Audit section below. Findings 4 and 5 are retained here
as historical record of what was fixed, not as new work from this branch.

### 4. Static Scene Rendering Has Been Split From Dynamic Runtime Work

`src/renderer.ts` now uploads the static field scene once through
`buildFieldGpuBuffer(...)`, and dynamic actors draw from prebuilt `GpuSrf`
buffers using model matrices.

The renderer still rebuilds or rewrites:

- camera-centered ground support geometry
- smoke and vapor upload arrays
- per-draw uniform blocks

The support-ground path now avoids that rebuild while the camera remains in the
same snapped 120-unit cell with the same ground color.

This is progress, but the browser path can still create avoidable `Float32Array`
and uniform upload churn on the hottest path.

### 5. Prebuilt Aircraft GPU Buffers Are Now Used

`src/main.ts` prebuilds `GpuSrf` buffers for every aircraft at load time, and
`src/flight.ts` passes the selected `state.gpuAircraft` into the
`WorldSnapshot.dynamicActors` list. `src/renderer.ts` binds those GPU buffers
and applies the actor transform through the model matrix uniform.

That removes the earlier aircraft world-space rebuild path from the scripted
flyby hot loop.

### 6. The Default Airport Raw Path Is Restored

`enhanceFieldForMap(...)` now leaves the default `airport` variant
source-faithful and reserves browser-only scene augmentation for
`airport-improved` and `airport-night`.

That restores an honest raw capture path without removing the showcase variants.

### 7. The Browser Visual Stack Is Now an Explicit Adaptation Track

The current renderer uses a browser-only environment descriptor for:

- procedural sky
- subtle `airport-night` aurora ribbons and angular point-sampled stars
- directional key light
- hemisphere ambient
- fog / haze
- camera-relative ground ring
- emissive runway, city, and warm light-pole accents

This is coherent showcase work, but it is no longer the original ground/sky +
camera-relative light behavior from `FLYBY.C` / `i3dg.c`.

The same adaptation track now includes authored airport-circulation cleanup for
`airport-improved` / `airport-night`: the synthetic support roads stay on the
apron and perimeter side of the field, and the small raw `sample.ter` patch is
no longer rendered as a bright square in top-down inspection views.

The `airport-night` showcase pass now also leans into a denser star field while
keeping runway paint cooler and less emissive than the daytime browser
variants, so the strip reads more like reflected paint than self-lit markings.

That same night pass now uses denser multicolor runway lighting and a heavier
distant light field: amber edge lights, green threshold bars, red runway-end
accents, blue taxiway lights, and warmer pole / horizon glows that are meant
to read closer to photographed airport approaches than to sparse debug markers.

The downtown adaptation track now also uses an authored Times Square-style
core: denser showcase towers flank a protected north-south fly-through
corridor, tall facades use adaptive full-height window grids, and recent
straight / loop downtown checks report no SRF collision at the sampled capture
frames. This remains browser-authored showcase work, not original-scene parity.

### 8. `flyby2_s` Inventory Now Matches `FLYBY2_S.INF`

The hardcoded list in `src/main.ts` now matches the 22 aircraft entries listed
in `FLYBY2/flyby2_s/FLYBY2_S.INF`.

That removes a source-audited inventory mismatch and prevents non-aircraft
assets from being randomized as flyby subjects.

### 9. Low-FPS Animation Still Differs from the Original Draw Cadence

The original maneuver loops call `DrawScreen`, then wait for one accepted
`PassedTime()` slice, then advance simulation.

The browser loop accumulates elapsed time and, once enough time has built up,
draws once and then advances as many fixed steps as needed. Under load, that
coalesces multiple simulation advances behind a single presented frame.

The fixed-step browser loop is better than tying motion directly to every RAF,
but it is still only partial parity with the original cadence.

**Update (Task 5):** `mainLoop` in `src/flight.ts` now calls `planFrameSteps`
(`src/frame-pacing.ts`) and, for each accepted `0.02s` slice (capped at
`MAX_STEPS_PER_FRAME = 5`), draws the current state and then advances the
simulation — matching the `DrawScreen` → `PassedTime()` → advance order in
`FlyByAhead`/`FlyByPitch`/`FlyByBank`/`FlyByTurn` in `FLYBY2/flyby2/FLYBY.C`.
The residual adaptation: a single RAF can only present one frame, so when more
than one slice is accepted in the same RAF (i.e. `overloaded` or multiple
steps), only the last of the per-step draws is actually visible on screen —
the earlier draws in that batch are overwritten before the browser presents.
This differs from the original, which runs on a loop where every `DrawScreen`
call reaches the display.

**Capture verification (2026-07-05):** deterministic before/after captures
(playwright chromium headless, `seed=1&scenario=runway&map=airport`,
`app=scriptedFlyby`) were run after this change landed. The post-cadence
capture shows the same runway scene as the pre-change capture — white PC2
centerline/threshold paint, hangars, tower, and aircraft all present with no
regression — and normal maneuver progression (`AHEAD`, ~100 units/sec motion
consistent with the original constant) with single-step frames visually
identical to the pre-change baseline. This closes out the "pending" note
above: the code-level cadence change is confirmed not to have altered the
visible scene under normal (non-overloaded) frame timing. The
last-draw-presented residual described above was not exercised by this
capture (it only manifests when more than one step is accepted in a single
RAF) and remains open.

### 10. Smoke Traversal Itself Is Not the Missing Parity Item Previously Claimed

The local `FLYBY2/flyby2/ASMOKE.C` iterates smoke tips backward for ribbon,
wire, trail, and solid smoke. The TypeScript port does the same.

The earlier doc claim about a missing forward anti-tremble traversal was not
supported by the checked-in `FLYBY2/` source tree and has been removed.

### 11. Per-Frame Uniform Rebuild Removed

`src/renderer.ts` previously recomputed the entire uniform block (view/proj,
camera basis, lighting, fog, sky, cloud, ground, emissive) from scratch for
every one of the ~18 draws per frame. `buildFrameUniformTemplate` now
computes the frame-constant portion once per `render()` call; each draw
copies that cached template into a reusable scratch buffer and only patches
the model-matrix floats (16-31). Covered by `src/renderer-utils.test.ts`.
This is a performance-only change with no visible behavior difference; the
post-cadence capture (Finding 9) used a build that includes this change and
shows no regression.

### 12. Smoke/Vapor Staging Arrays and Identical Frames Reused

`src/flight.ts` previously allocated fresh `Float32Array`s for smoke and
vapor ribbon/line geometry on every frame. Four `FloatWriter` instances
(`smokeLitWriter`, `smokeLineWriter`, `vaporLitWriter`, `vaporLineWriter`,
from the new `src/float-writer.ts`) are now held across frames and reused as
growable staging buffers passed into `drawSmoke`. A subsequent cache in
`src/flight.ts` keys the combined smoke/vapor result by simulation time, smoke
path counts/type, and eye position. Changed simulation or camera states still
rebuild dynamic geometry, while repeated paused-state renders reuse the same
typed-array views. A paused smoke-heavy browser capture recorded one build and
137 reuses over a 500 ms observation window. Covered by
`src/float-writer.test.ts`, updated `src/smoke.test.ts` cases, and the capture
matrix smoke cases.

### 13. Runtime LOD Restored and Exercised With Finite Data

`ifield.c`'s `BiCheckLod` distance-culls per-object geometry against a
per-object `lodDist`. The browser renderer had been building all field
geometry with `eye=null`, which short-circuited that check and always drew
everything regardless of `lodDist`. `partitionFieldForLod` (in
`src/renderer.ts`) now splits each `Field` into an unlimited-LOD `base`
(built into the existing static buffers unchanged) plus per-object
LOD-limited chunks built into their own small GPU buffers, distance-culled
against the eye position in `render()`. A follow-up fix corrected the
"unlimited" sentinel: `lodDist <= 0` is LOD-limited (visible only at
distance 0, i.e. effectively never) per `BiCheckLod`/the existing
`isWithinLod` helper, not "no limit" — the real unlimited sentinel is the
FLD parser's default of 10,000,000 for "no LOD keyword present". Both changes
are unit-tested in `src/renderer-lod.test.ts`.

Production scene assets still use the unlimited sentinel, so normal airport
appearance remains unchanged. `public/data/lod-validation.fld` now provides an
isolated capture fixture with two tower chunks at `LOD 300`: one inside and one
outside the scenario camera radius. The capture matrix loads this fixture only
through the allowlisted `validationField=lod-validation.fld` query and asserts
renderer metadata of two total chunks and exactly one visible chunk. The
captured frame shows the near tower and omits the far tower, closing the prior
"structural but dormant" validation gap without modifying the raw airport.

## Performance Audit

### Highest-Impact CPU Issues

- smoke / vapor geometry is recomputed for changed active states; identical
  paused-state frames reuse cached geometry (Finding 12)
- debug HUD DOM churn during active playback in the `scriptedFlyby` path
  (`src/main.ts` render-debug overlay); the separate `freeFlight`/`drive`
  game HUD was switched to patch-on-change `textContent` updates via
  `GameHudView` (Task 4 / `src/sim/hud.ts`) and no longer rebuilds
  `innerHTML` every frame

_(Resolved since prior audit: per-frame `buildFieldSceneGeometry`/
`buildAircraftGeometry` and per-draw ground-ring rebuilds were already fixed
before this branch — see the "Resolved Since Prior Audit" note above finding 4. Repeated identical uniform uploads before every draw were fixed by Task 1
— Finding 11.)_

### Missing Performance Features vs Original Runtime Intent

- no per-object bounds/frustum rejection before static GPU chunk submission;
  static CPU tessellation itself is upload-time only
- smoke and vapor geometry rebuilds for changed active states; identical
  paused-state frames now reuse the cached geometry

_(Resolved since prior audit: persistent static field mesh residency and
model-space aircraft draw via prebuilt GPU buffers were already in place
before this branch — see findings 4 and 5. Smoke and vapor now use separate
`FloatWriter` staging buffers per Finding 12, addressing "no clean separation
of smoke and vapor buffer ownership".)_

## Missing or Divergent Behavior vs Original

These are the main items still missing or materially divergent from the local
`FLYBY2/` codebase:

- browser showcase lighting/sky path replaces the original baseline visual path
- draw cadence now matches `PassedTime()`'s draw-then-advance-per-slice order
  (Task 5 / Finding 9); the residual is that a single RAF can only present
  one frame, so an overloaded frame only shows its last accepted-slice draw
- SRF collision remains a coarse bounding-box helper
- runtime LOD culling is structurally restored and exercised by the isolated
  finite-LOD capture fixture (Finding 13)

## Suggested Next Verification Targets

1. Compare the deterministic maneuver and smoke matrix against captures from
   the original executables, prioritizing figure-eight near-camera smoke.
2. Profile active smoke-heavy playback and optimize only if geometry rebuilds
   remain material after identical-frame caching (Finding 12).
3. Address the single-frame-presentation cadence residual (Finding 9).
4. Re-run parity captures after those changes and update this report again.

## Definition of Done

The WebGPU port should only be called complete when all of the following are
true:

1. `bun run build` passes cleanly.
2. A raw original-airport validation mode exists and has fresh deterministic captures.
3. The six maneuvers match original timing and framing on representative runs.
4. `PC2`, `PLT`, terrain, and smoke behavior are checked against the original.
5. `flyby2_s` matches the original bundle inventory and defaults.
6. Browser-only enhancements are documented separately from parity claims.

Until then, the correct label is:

**Active source-faithful reimplementation with documented browser-side renderer divergence.**
