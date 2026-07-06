# Third-Person Flight Simulator Plan

## Summary

The repository already has two runtime families:

- `scriptedFlyby`: parity-focused screensaver playback tied to `FLYBY.C`
- `freeFlight` / `drive`: browser-only gameplay sandboxes in [`src/game-runtime.ts`](../src/game-runtime.ts)

The gameplay stack is functional, but it is still a thin sandbox:

- one hardcoded aircraft spec and one hardcoded car spec
- basic terrain and obstacle collision
- no simulator-grade scenario, replay, or vehicle-system architecture

The goal is to grow the browser gameplay path into a third-person flight simulator
while preserving the source-faithful parity path.

**Status (2026-07-05):** the two items above that read "monolithic runtime
ownership" and "one dynamic actor" in earlier drafts of this plan are no
longer accurate. Physics stepping is now pure functions under
`src/sim/physics/` with `GameRuntime` acting as a thin adapter, and
`GameRuntime` owns an `actors: SimActor[]` list with a working
(unwired-to-UI) `addTrafficActor` API — see Phase 1 status below. Aircraft
and car specs are still single hardcoded entries (Phase 3, not started).

## Product Direction

- Primary milestone: playable vertical slice
- Experience target: simcade
- Runtime strategy: shared simulation core, parity runtime kept behavior-isolated
- Camera target: strong third-person chase camera plus orbit and cockpit
- Flight loop target: takeoff, fly, land
- Vehicle scope: small aircraft fleet, keep cars viable in the shared runtime
- Gameplay roadmap order: Flight -> Airshow -> Combat
- Input priority: keyboard and gamepad first-class in milestone one

## Architecture

### Runtime split

- Keep `scriptedFlyby` as the parity runtime
- Build simulator code under a dedicated `src/sim/` module tree
- Share only low-level services across both tracks:
  - asset loading
  - renderer snapshot types
  - world queries
  - math helpers

### Simulator subsystems

Refactor the current gameplay path into:

- `SimulationRuntime`
- `VehicleSimulation`
- `VehicleController`
- `CameraSystem`
- `WorldSystem`
- `ScenarioSystem`
- `HudSystem`
- `ReplayRecorder`

### Data model additions

Add simulator-facing types for:

- `SimulationSnapshot`
- `VehicleInstance`
- `AircraftSpec`
- `AircraftConfigurationState`
- `VehicleRegistry`
- `RunwayDefinition`
- `SpawnPreset`
- `ScenarioDefinition`

## Milestones

## Phase 0: Establish the Boundary

- Add a dedicated `src/sim/` boot path for gameplay modes
- Stop wiring gameplay startup directly from `main.ts` into the monolithic runtime
- Document simulator work separately from parity tracking

## Phase 1: Shared Simulation Core

- Split fixed-step loop, input, camera, HUD, and vehicle physics into subsystems
- Support multiple dynamic actors in simulator snapshots
- Keep `freeFlight` and `drive` on the same simulation shell

**Status (2026-07-05):** Delivered.

- Aircraft/car physics stepping is extracted into pure functions
  (`stepAircraftPhysics`, `stepCarPhysics`) plus shared math/adapter helpers
  in `src/sim/physics/physics-math.ts`; `GameRuntime` now only builds the
  `PhysicsWorld` adapter (`sampleGround` / `resolveObstacle` /
  `constrainPointAboveGround`) and calls into the pure functions. Behavior is
  unchanged (characterization tests cover throttle, ground clamp, airborne
  fall-through, and obstacle-collision routing, including the car's
  velocity-overwrite quirk, preserved verbatim).
- `GameRuntime` now owns `actors: SimActor[]` instead of a single
  vehicle/previousPose/actor triple; `actors[0]` remains the input-driven
  player referenced by camera, HUD, crash handling, and reset.
  `buildSnapshot` maps every actor into `WorldSnapshot.dynamicActors`, and
  `addTrafficActor(spec, asset, state)` exposes the multi-actor API (no UI
  wiring yet — traffic spawning is future work, not implemented in this
  phase).
- HUD, input, and camera already lived in dedicated `src/sim/` modules from
  Phase 0; this phase's HUD change was a rendering optimization
  (`GameHudView` patches `textContent` per field instead of rebuilding
  `innerHTML` every frame) rather than a subsystem boundary change.
- `freeFlight` and `drive` remain on the shared `GameRuntime` shell; a
  2026-07-05 boot-capture pass confirms both still spawn correctly (F-16 on
  runway centerline with live HUD runway telemetry; drive mode grounded with
  suspension telemetry) after the physics extraction and multi-actor change.

## Phase 2: Aircraft Vertical Slice

- Runway start and airborne start scenarios
- Simcade aircraft handling with explicit takeoff and landing behavior
- Chase, orbit, and cockpit cameras
- Flight HUD with landing-relevant telemetry
- Crash/recovery flow

**Status (2026-07-05): Partial.**

Delivered this branch:

- Body-rate attitude integration (`integrateBodyRates` in
  `src/sim/physics/attitude.ts`): the aircraft's world-space forward/up basis
  now rotates by body-axis angular rates (Rodrigues rotation) instead of
  directly summing Euler rates on `attitude.h/p/b`. The pitch clamp that
  previously prevented flipping through vertical
  (`clampCameraPitch` applied to the vehicle) is removed from the vehicle
  path, so loops are now physically possible; `clampCameraPitch` still
  applies to camera trim only. Near-level-flight handling equivalence with
  the previous direct-Euler-rate behavior is characterization-tested.
- Touchdown/crash classification (`classifyTouchdown` in
  `src/sim/physics/touchdown.ts`): hard sink rate (>8), excessive bank
  (>25°), nose-first pitch (<-12°), or fast off-runway contact (>30 units/sec)
  now trigger a `condition: "crashed"` state, freezing physics stepping
  (camera still updates) and zeroing velocity. HUD shows "crashed — press R";
  the existing `R` reset path already rebuilds the vehicle with
  `condition: "ok"`.

Still remaining for this phase:

- runway-start / airborne-start scenarios exist as spawn presets
  (`?spawn=airborne|runway|approach`) but there is no scripted
  takeoff-to-landing scenario flow or scoring/completion criteria
- chase, orbit, and cockpit camera modes already exist in `src/sim/camera.ts`
  (pre-dating this branch, unchanged by it); remaining polish is tuning and
  input ergonomics (e.g. orbit zoom/trim feel), not new camera modes
- HUD has runway/speed/state telemetry but no dedicated landing-quality
  readout (e.g. sink rate at touchdown, glide slope deviation)
- crash/recovery is a hard freeze-and-manual-reset; there is no soft
  recovery, damage model, or scoring around crash severity

## Phase 3: Small Fleet Support

- Move aircraft tuning into data-driven specs
- Add 2-3 aircraft with shared runtime code
- Add aircraft selection and spawn presets

## Phase 4: Airshow Hooks

- Player smoke ownership
- Replay/event recording hooks
- Scoring hooks for aerobatic or landing events

## Phase 5: Combat Hooks

- Reserve interfaces for targets, hardpoints, damage, and mission triggers
- Do not implement combat in milestone one

## Acceptance Criteria

Milestone one is complete when:

- `scriptedFlyby` still behaves as the parity-only path
- gameplay modes boot through the simulator runtime entrypoint
- player can take off, fly a circuit, and land
- keyboard and gamepad are both viable
- at least two aircraft can share the same runtime path
- chase, orbit, and cockpit cameras all work

## Verification

After each non-trivial simulator phase:

1. Run `bun run build`
2. Run `bun test`
3. Inspect the browser build
4. Update [`spec/10-implementation-plan.md`](./10-implementation-plan.md) and [`spec/validation-report.md`](./validation-report.md) with the actual simulator status
