# Third-Person Flight Simulator Plan

## Summary

The repository already has two runtime families:

- `scriptedFlyby`: parity-focused screensaver playback tied to `FLYBY.C`
- `freeFlight` / `drive`: browser-only gameplay sandboxes in [`src/game-runtime.ts`](../src/game-runtime.ts)

The gameplay stack is functional, but it is still a thin sandbox:

- one hardcoded aircraft spec and one hardcoded car spec
- monolithic runtime ownership
- basic terrain and obstacle collision
- one dynamic actor
- no simulator-grade scenario, replay, or vehicle-system architecture

The goal is to grow the browser gameplay path into a third-person flight simulator
while preserving the source-faithful parity path.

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

## Phase 2: Aircraft Vertical Slice

- Runway start and airborne start scenarios
- Simcade aircraft handling with explicit takeoff and landing behavior
- Chase, orbit, and cockpit cameras
- Flight HUD with landing-relevant telemetry
- Crash/recovery flow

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
