# Rendering & Simulation Improvements Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the remaining per-frame CPU/alloc churn in the WebGPU renderer, restore original-engine LOD behavior, bring scripted-flyby draw cadence closer to `FLYBY.C` parity, and advance the browser simulator from the Phase 0 adapter to testable, physically saner vehicle simulation (spec/11 Phase 1–2).

**Architecture:** Two independent tracks. Track A (rendering) keeps the existing single-pass `Renderer.render(WorldSnapshot)` design and optimizes inside it: split frame-constant uniforms from per-draw model matrices, reuse CPU vertex staging arrays, chunk the static field by LOD node, and stop rebuilding HUD DOM every frame. Track B (sim) extracts vehicle physics out of the monolithic `GameRuntime` into pure functions under `src/sim/physics/`, fixes aircraft rotational kinematics (currently Euler-rate integration with a pitch clamp that forbids loops), and adds a landing/crash flow. Parity rules from `AGENTS.md` apply: scripted-flyby changes must be validated against `FLYBY2/flyby2/FLYBY.C`, not aesthetics.

**Tech Stack:** TypeScript 5.9, WebGPU, Vite 8, Vitest 3, Bun. Lint via oxlint, format via oxfmt.

## Global Constraints

- Run `bun run lint`, `bun run format:fix`, and `bun run build` before every commit (AGENTS.md verification rules).
- Tests run with `bun run test` (vitest run); target a single file with `bunx vitest run <file>`.
- `scriptedFlyby` is the parity path: no behavior change there without checking `FLYBY2/flyby2/FLYBY.C`; browser-only behavior must be labeled adaptation in `spec/`.
- Do not modify assets under `public/data/`.
- Fixed steps: scripted flyby uses `SIMULATION_STEP = 0.02` (flight.ts:57); game runtime uses `FIXED_STEP = 1/120` (game-runtime.ts:28). Neither constant changes in this plan.
- Vertex strides are fixed: `LIT_STRIDE = 13`, `UNLIT_STRIDE = 6` (renderer.ts:38-40).
- If a change materially affects behavior, update `spec/validation-report.md` and `spec/10-implementation-plan.md` in the same commit (AGENTS.md rule); Task 10 does the final sweep.

---

## Current-State Review (why these tasks)

Findings from the 2026-07-05 code audit (`src/renderer.ts`, `src/flight.ts`, `src/game-runtime.ts`, `src/smoke.ts`, `spec/validation-report.md`):

**Already fixed since the last validation report** (do not redo): static field geometry is uploaded once via `buildFieldGpuBuffer` (renderer.ts:776); dynamic actors draw from prebuilt `GpuSrf` model buffers with a per-draw model matrix (renderer.ts:1129); smoke/vapor GPU buffers use a 3-deep ring (renderer.ts:98-141).

**Rendering issues still present:**

1. **Per-draw uniform churn.** `render()` calls `bindFrameUniforms` ~18 times per frame; each call runs `makeUniformData`, which allocates a fresh `Float32Array(140)` and recomputes all frame-constant data (camera basis, environment, sky, fog) even though only the model matrix differs between draws (renderer.ts:813-926).
2. **LOD is permanently disabled for static geometry.** `buildFieldGpuBuffer` calls `buildFieldSceneGeometry(field, null, ...)` — the `eye: null` path skips every `isWithinLod` check, so all `LOD`-tagged field objects render at all distances, diverging from `ifield.c` and wasting fill/vertex work (renderer.ts:778, 2034).
3. **Smoke CPU staging churn.** `drawSmoke` builds two JS `number[]`s and news two `Float32Array`s per call, twice per frame (smoke + vapor) (smoke.ts:396-416).
4. **HUD DOM churn.** `GameRuntime.render()` reassigns `hudRoot.innerHTML` on every RAF (game-runtime.ts:515), forcing parse + layout at display rate.
5. **Draw cadence partial parity.** The scripted loop draws once, then advances _all_ accumulated steps (flight.ts:1507-1514). `FLYBY.C` draws after each accepted `PassedTime()` slice, so under load the original shows every step and the port coalesces them (validation-report finding 9).

**Sim issues still present:**

6. **Phase 0 only.** `src/sim/runtime.ts` is a passthrough to the monolithic `GameRuntime`; physics, camera, HUD, input, and snapshot assembly all live in one class, and none of the physics is unit-testable (spec/11 Phase 1 not started).
7. **Aircraft attitude integration is wrong for a flight sim.** Body rates are applied directly to Euler `h/p/b` (game-runtime.ts:296-304): roll and yaw don't couple at bank, and `clampCameraPitch` on the vehicle pitch makes loops impossible — a stated Phase 2 requirement ("takeoff, fly, land" plus aerobatics for Airshow).
8. **No landing/crash flow.** Aircraft ground handling is a hard `ground.height + 6` floor clamp (game-runtime.ts:331-337); there is no touchdown classification, gear notion, crash state, or recovery, which Phase 2 requires.
9. **Single hardcoded actor.** `WorldSnapshot.dynamicActors` is an array, but the runtime owns exactly one vehicle (game-runtime.ts:507).

Task map: rendering issues 1–5 → Tasks 1–5; sim issues 6–9 → Tasks 6–9; doc sweep → Task 10. Tasks within a track are ordered but the two tracks are independent.

---

## File Structure

```
src/
  renderer.ts                      # Tasks 1, 3: uniform split, LOD chunk draw
  float-writer.ts                  # Task 2: NEW reusable growable Float32 staging buffer
  float-writer.test.ts             # Task 2: NEW
  smoke.ts                         # Task 2: drawSmoke uses FloatWriter
  types.ts                         # Task 3: GpuField chunks; Task 8: vehicle condition
  flight.ts                        # Task 5: draw-per-step cadence
  frame-pacing.ts                  # Task 5: NEW pure cadence planner
  frame-pacing.test.ts             # Task 5: NEW
  game-runtime.ts                  # Tasks 4, 6, 7, 8, 9: delegates to sim modules
  sim/
    hud.ts                         # Task 4: pure string model + DOM patcher
    hud.test.ts                    # Task 4: NEW
    physics/
      aircraft-physics.ts          # Task 6: NEW pure aircraft step (moved from game-runtime)
      aircraft-physics.test.ts     # Tasks 6, 7, 8: NEW
      car-physics.ts               # Task 6: NEW pure car step (moved from game-runtime)
      car-physics.test.ts          # Task 6: NEW
      attitude.ts                  # Task 7: NEW body-rate attitude integrator
      attitude.test.ts             # Task 7: NEW
      touchdown.ts                 # Task 8: NEW touchdown/crash classifier
      touchdown.test.ts            # Task 8: NEW
    runtime.ts                     # Task 9: owns actor list, becomes real runtime shell
  renderer-lod.test.ts             # Task 3: NEW chunk partition tests
  renderer-utils.test.ts           # Task 1: extend for uniform template
spec/
  validation-report.md             # Task 10 (and per-task notes where behavior changes)
  10-implementation-plan.md        # Task 10
```

---

## Track A — Rendering

### Task 1: Split frame-constant uniforms from per-draw model matrix

**Files:**

- Modify: `src/renderer.ts:813-935` (makeUniformData / bindFrameUniforms)
- Test: `src/renderer-utils.test.ts`

**Interfaces:**

- Produces: exported pure function `buildFrameUniformTemplate(viewProj: Float32Array, eye: PosAtt, prj: Projection, environment: MapEnvironment, width: number, height: number): Float32Array` (length 140, model-matrix slot [16..32) left as zeros). Renderer gains private `frameTemplate: Float32Array` reused across draws; `bindFrameUniforms` keeps its current signature but only patches floats 16–31 into a copy of the template.

- [ ] **Step 1: Write the failing test**

Append to `src/renderer-utils.test.ts`:

```ts
import { buildFrameUniformTemplate } from "./renderer";

describe("buildFrameUniformTemplate", () => {
  it("writes frame data once and leaves the model slot zeroed", () => {
    const viewProj = new Float32Array(16).fill(2);
    const eye = { p: { x: 1, y: 2, z: 3 }, a: { h: 0, p: 0, b: 0 } };
    const prj = getStdProjection(640, 480);
    const template = buildFrameUniformTemplate(viewProj, eye, prj, TEST_ENV, 640, 480);
    expect(template.length).toBe(140);
    expect(Array.from(template.subarray(0, 16))).toEqual(Array(16).fill(2));
    expect(Array.from(template.subarray(16, 32))).toEqual(Array(16).fill(0));
    // eye position lands at floats 44..47
    expect(template[44]).toBe(1);
    expect(template[45]).toBe(2);
    expect(template[46]).toBe(3);
  });
});
```

`TEST_ENV` is a minimal `MapEnvironment` literal; copy the shape from an existing test fixture in `renderer-matrices.test.ts` or build one inline with all fields the current `makeUniformData` reads (keyLight, hemisphere, fog, sky, cloud, ground, emissive — read renderer.ts:813-926 for the full list and give each channel a distinct constant so offsets are verifiable).

- [ ] **Step 2: Run test to verify it fails**

Run: `bunx vitest run src/renderer-utils.test.ts`
Expected: FAIL — `buildFrameUniformTemplate` is not exported.

- [ ] **Step 3: Implement**

In `src/renderer.ts`, hoist the body of `makeUniformData` into a module-level exported function that takes `width`/`height` as parameters instead of `this`, and skips `data.set(model, 16)`:

```ts
export function buildFrameUniformTemplate(
  viewProj: Float32Array,
  eye: PosAtt,
  prj: Projection,
  environment: MapEnvironment,
  width: number,
  height: number
): Float32Array {
  const data = new Float32Array(Renderer.UNIFORM_FLOAT_COUNT);
  data.set(viewProj, 0);
  // floats 16..31 (model matrix) intentionally left zero; patched per draw
  const basis = getCameraBasis(eye);
  writeVec4(data, 32, basis.right.x, basis.right.y, basis.right.z, 0);
  // ... every remaining writeVec4/writeColor4 line moved verbatim from makeUniformData,
  // with `this.width`/`this.height` replaced by the parameters.
  return data;
}
```

Then in the Renderer:

```ts
private frameTemplate: Float32Array | null = null;
private drawScratch = new Float32Array(Renderer.UNIFORM_FLOAT_COUNT);

// At the top of render(), after computing viewProj:
this.frameTemplate = buildFrameUniformTemplate(
  viewProj, eye, prj, environment, this.width, this.height
);
```

Rewrite `bindFrameUniforms` (keep the signature so the 18 call sites don't change) to copy the template into `drawScratch`, set the model matrix at offset 16, and upload `drawScratch` to the draw's slot. Delete `makeUniformData`.

- [ ] **Step 4: Run tests, lint, build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass.

- [ ] **Step 5: Visual check + commit**

Run `bun run dev`, load `/?app=freeflight` and the default scripted mode; confirm the scene renders identically (sky, fog, lighting, aircraft). Then:

```bash
git add src/renderer.ts src/renderer-utils.test.ts
git commit -m "perf(renderer): build frame uniforms once per frame, patch model matrix per draw"
```

---

### Task 2: Reusable Float32 staging writer for smoke/vapor

**Files:**

- Create: `src/float-writer.ts`, `src/float-writer.test.ts`
- Modify: `src/smoke.ts` (drawSmoke, insSmokeTips and the push call sites at smoke.ts:169, 174-175, 338)
- Modify: `src/renderer.ts:1074-1122` and `src/flight.ts:1612-1613` only if types need widening (see Step 3)

**Interfaces:**

- Produces: `class FloatWriter { push(...values: number[]): void; get length(): number; view(): Float32Array; reset(): void }` where `view()` returns a `subarray` of the internal buffer (valid until the next `reset()`), growing by doubling.
- `drawSmoke(cla, inst, ctim, eye, litWriter: FloatWriter, lineWriter: FloatWriter): { lit: Float32Array; lines: Float32Array }` — callers own the writers so smoke and vapor keep separate buffers (preserving the buffer-ownership separation noted in validation-report finding 2).

- [ ] **Step 1: Write the failing test**

`src/float-writer.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { FloatWriter } from "./float-writer";

describe("FloatWriter", () => {
  it("accumulates values and exposes an exact-length view", () => {
    const w = new FloatWriter(4);
    w.push(1, 2, 3);
    w.push(4, 5);
    expect(w.length).toBe(5);
    expect(Array.from(w.view())).toEqual([1, 2, 3, 4, 5]);
  });

  it("grows past its initial capacity", () => {
    const w = new FloatWriter(2);
    for (let i = 0; i < 100; i++) w.push(i);
    expect(w.length).toBe(100);
    expect(w.view()[99]).toBe(99);
  });

  it("reset reuses the buffer without reallocating", () => {
    const w = new FloatWriter(8);
    w.push(1, 2, 3);
    const before = w.view().buffer;
    w.reset();
    expect(w.length).toBe(0);
    w.push(9);
    expect(w.view().buffer).toBe(before);
    expect(Array.from(w.view())).toEqual([9]);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `bunx vitest run src/float-writer.test.ts`
Expected: FAIL — module not found.

- [ ] **Step 3: Implement**

`src/float-writer.ts`:

```ts
// Growable Float32 staging buffer reused across frames to avoid per-frame
// number[] + Float32Array allocation on the smoke/vapor hot path.
export class FloatWriter {
  private data: Float32Array;
  private count = 0;

  constructor(initialCapacity = 1024) {
    this.data = new Float32Array(Math.max(1, initialCapacity));
  }

  get length(): number {
    return this.count;
  }

  push(...values: number[]): void {
    const needed = this.count + values.length;
    if (needed > this.data.length) {
      let capacity = this.data.length * 2;
      while (capacity < needed) capacity *= 2;
      const next = new Float32Array(capacity);
      next.set(this.data.subarray(0, this.count));
      this.data = next;
    }
    for (const value of values) this.data[this.count++] = value;
  }

  view(): Float32Array {
    return this.data.subarray(0, this.count);
  }

  reset(): void {
    this.count = 0;
  }
}
```

In `src/smoke.ts`: change the internal geometry-emitting helpers (`insSmokeTips` and everything under it that takes `litVerts: number[]` / `lineVerts: number[]`) to accept `FloatWriter` — the `.push(...)` call sites compile unchanged. Change `drawSmoke` to:

```ts
export function drawSmoke(
  cla: SmokeClass,
  inst: SmokeInst,
  ctim: number,
  eye: PosAtt,
  litWriter: FloatWriter,
  lineWriter: FloatWriter
): { lit: Float32Array; lines: Float32Array } {
  litWriter.reset();
  lineWriter.reset();
  const eyePos = eye.p;
  for (let i = 0; i < inst.nTip; i++) {
    const nSta = inst.tip[i * 2 + 1];
    const nEnd = inst.tip[i * 2];
    if (nSta > nEnd && inst.pth.length > 0) {
      insSmokeTips(cla, inst, nEnd, nSta, ctim, eyePos, litWriter, lineWriter);
    }
  }
  return { lit: litWriter.view(), lines: lineWriter.view() };
}
```

In `src/flight.ts` `drawScreen` (flight.ts:1612-1613): create four module-level (or `AppState`-held) writers — `smokeLitWriter`, `smokeLineWriter`, `vaporLitWriter`, `vaporLineWriter` — and pass them through. Smoke and vapor must NOT share writers: the renderer uploads smoke geometry before vapor geometry is consumed within the same frame.

`renderer.render` already copies the arrays into GPU buffers via `writeBuffer` synchronously, so subarray views are safe.

- [ ] **Step 4: Update smoke tests and run everything**

`src/smoke.test.ts` calls `drawSmoke`; update call sites to pass `new FloatWriter(), new FloatWriter()`. Assert existing expected outputs still hold (they compare produced vertex data — output values must be byte-identical to before).

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass.

- [ ] **Step 5: Visual check + commit**

Scripted mode with smoke-heavy maneuvers (loop/roll) should look unchanged.

```bash
git add src/float-writer.ts src/float-writer.test.ts src/smoke.ts src/smoke.test.ts src/flight.ts
git commit -m "perf(smoke): reuse Float32 staging writers instead of per-frame arrays"
```

---

### Task 3: Restore runtime LOD via chunked static field buffers

**Files:**

- Modify: `src/types.ts` (GpuField), `src/renderer.ts` (buildFieldGpuBuffer, render, buildFieldSceneGeometry/accumulateFieldGeometry)
- Create: `src/renderer-lod.test.ts`
- Reference: `FLYBY2/impulse/src/ifield.c` (LOD semantics), `src/renderer.ts:2022-2076` (current traversal), `isWithinLod` in renderer.ts

**Interfaces:**

- Produces: exported pure function `partitionFieldForLod(field: Field): { base: Field; lodChunks: Array<{ center: Vec3; lodDist: number; field: Field }> }`. Objects whose `lodDist` is unlimited go into `base`; each LOD-limited top-level object becomes a single-object chunk `Field` recording its world center and `lodDist`. Nested `FLD` children with their own LOD land in chunks recursively with composed transforms. Note: the "unlimited" sentinel is `lodDist` unset/non-finite or `>= 10000000` — the FLD parser default for "no LOD keyword present" (matches `BiReadSrf`/`BiReadTer`/`BiReadPc2`/`BiReadFld` in ifield.c). `lodDist <= 0` is NOT unlimited: per `BiCheckLod`/`isWithinLod` (renderer.ts), `lodDist = 0` means "visible only at distance 0" (effectively never), so it must fall through to the normal per-chunk distance test like any other finite value.
- `GpuField` gains `lodChunks: Array<{ center: Vec3; lodDist: number; sceneLit: GpuPrimitive; sceneShadow: GpuPrimitive; sceneUnlit: GpuPrimitive; sceneLines: GpuPrimitive; scenePoints: GpuPrimitive; overlayUnlit: GpuPrimitive; overlayLines: GpuPrimitive; overlayPoints: GpuPrimitive }>`. Existing top-level primitives now hold only `base` geometry.
- `render()` draws base primitives as today, then for each chunk where `distance(eye.p, chunk.center) <= chunk.lodDist` draws that chunk's non-empty primitives with the same pipelines and ordering (overlays with overlays, scene with scene — preserve the existing overlay-before-scene pass order for every chunk).

**Consumes:** Task 1's `bindFrameUniforms` (unchanged signature). Note `MAX_UNIFORM_DRAWS = 64` (renderer.ts:61): with N chunks the worst case adds up to 8 draws per chunk. Count chunks in `airport.fld`/`downtown.fld` at load; if `18 + 8 × chunkCount` can exceed 64, raise `MAX_UNIFORM_DRAWS` accordingly in the same change.

- [ ] **Step 1: Write the failing partition test**

`src/renderer-lod.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { partitionFieldForLod } from "./renderer";
import type { Field } from "./types";

function emptyField(): Field {
  return { srf: [], ter: [], plt: [], pc2: [], fld: [], rgn: [] } as unknown as Field;
}

describe("partitionFieldForLod", () => {
  it("keeps unlimited objects in base and splits LOD objects into chunks", () => {
    const field = emptyField();
    const posAt = (x: number) => ({ p: { x, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } });
    field.srf.push(
      {
        fn: "a.srf",
        id: "a",
        pos: posAt(0),
        lodDist: 10000000,
        srf: { vertices: [], polygons: [] },
      },
      { fn: "b.srf", id: "b", pos: posAt(500), lodDist: 3000, srf: { vertices: [], polygons: [] } }
    );
    const { base, lodChunks } = partitionFieldForLod(field);
    expect(base.srf.map((s) => s.id)).toEqual(["a"]);
    expect(lodChunks).toHaveLength(1);
    expect(lodChunks[0].lodDist).toBe(3000);
    expect(lodChunks[0].center.x).toBe(500);
    expect(lodChunks[0].field.srf[0].id).toBe("b");
  });
});
```

Adjust the `Field`/`FieldSrf` literal shapes to match `src/types.ts` exactly (read the type first; add any required fields to the fixtures). If `isWithinLod` uses a different "unlimited" sentinel than `0`, mirror that.

- [ ] **Step 2: Run test to verify it fails**

Run: `bunx vitest run src/renderer-lod.test.ts`
Expected: FAIL — `partitionFieldForLod` not exported.

- [ ] **Step 3: Implement partition + chunked upload + chunked draw**

In `src/renderer.ts`:

1. Implement `partitionFieldForLod` by walking the same collections as `accumulateFieldGeometry` (srf/ter/plt/pc2/fld). For each entry: `lodDist` unlimited → clone into `base`; otherwise wrap in a one-object `Field` chunk with `center` = the object's composed world position (use `composePosAttSafe(entry.pos, root, ...)` with the identity root, same as the current traversal). For nested `fld` children, recurse with the composed parent transform; a child with unlimited LOD inside a LOD-limited parent belongs to the parent's chunk.
2. In `buildFieldGpuBuffer`, call `partitionFieldForLod(field)`, build base primitives from `base` exactly as today, and for each chunk run `buildFieldSceneGeometry(chunk.field, null, lightDirection)` and create its primitive set. Skip chunks whose total vertex count is 0.
3. In `render()`, after each base primitive draw block, iterate `fieldGpu.lodChunks`, compute `dx/dy/dz` from `eye.p` to `chunk.center`, and draw the chunk's primitives when `dx*dx + dy*dy + dz*dz <= chunk.lodDist * chunk.lodDist`. Keep overlay draws inside the overlay section and scene draws inside the scene section so painter ordering for PC2 overlays is preserved.

- [ ] **Step 4: Run tests + build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass.

- [ ] **Step 5: Parity capture + commit**

```bash
bun run dev &   # note the port
bun run capture:parity -- 'http://127.0.0.1:<port>/?seed=1&scenario=runway&map=airport' /tmp/flyby-lod-airport.png
```

Compare against a pre-change capture of the same URL: near-field content must be identical; distant LOD-tagged objects may now correctly disappear (that is the parity fix, matching `ifield.c` — verify the specific dropped objects carry `LOD` in `public/data/airport.fld` before accepting the diff). Record the result in `spec/validation-report.md` (LOD row moves from divergent to ported).

```bash
git add src/renderer.ts src/renderer-lod.test.ts src/types.ts spec/validation-report.md
git commit -m "feat(renderer): restore runtime LOD with chunked static field buffers"
```

---

### Task 4: HUD updates without per-frame innerHTML

**Files:**

- Modify: `src/sim/hud.ts`, `src/game-runtime.ts:513-527`
- Create: `src/sim/hud.test.ts`

**Interfaces:**

- Produces: `buildGameHudStrings(model: GameHudModel): GameHudStrings` where `GameHudStrings = { title: string; badge: string; speed: string; rpm: string; state: string; camera: string; primary: string; secondary: string; runway: string }` (pure, unit-tested), and `class GameHudView { constructor(root: HTMLElement); update(model: GameHudModel): void }` which builds the current markup skeleton once with one `<strong>`/`<span>` per field, keeps element references, and on `update` compares each new string to the last-applied one, assigning `textContent` only on change.
- Consumes: existing `GameHudModel` (sim/hud.ts).

- [ ] **Step 1: Write the failing test**

`src/sim/hud.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { buildGameHudStrings, type GameHudModel } from "./hud";

function model(): GameHudModel {
  return {
    vehicle: {
      spec: { kind: "aircraft" },
      position: { x: 0, y: 152.34, z: 0 },
      linearVelocity: { x: 3, y: 4, z: 0 },
      engineRpm: 1834.6,
      aoaDeg: 4.26,
      stall: 0.125,
      steer: 0,
      wheelCompression: [0, 0, 0, 0],
    } as GameHudModel["vehicle"],
    cameraMode: "chase",
    paused: false,
    spawnMode: "runway",
    aircraftName: "Test Craft",
    cameraDistance: 42.5,
    runwayState: { runway: null, lateralOffset: 0, distanceToThreshold: 0, headingErrorDeg: 0 },
  };
}

describe("buildGameHudStrings", () => {
  it("formats aircraft telemetry", () => {
    const s = buildGameHudStrings(model());
    expect(s.speed).toBe("5.0 m/s");
    expect(s.rpm).toBe("1835");
    expect(s.state).toBe("live");
    expect(s.primary).toBe("alt 152.3 m | spawn runway");
    expect(s.secondary).toBe("aoa 4.3 deg | stall 13%");
    expect(s.runway).toBe("rw off-field");
  });
});
```

Cast fixtures only as far as the fields `buildGameHudStrings` reads; match `RunwayApproachState` field names from `src/types.ts`.

- [ ] **Step 2: Run test to verify it fails**

Run: `bunx vitest run src/sim/hud.test.ts`
Expected: FAIL — `buildGameHudStrings` not exported.

- [ ] **Step 3: Implement**

Refactor `buildGameHudMarkup`'s string logic into `buildGameHudStrings` (identical formatting; `buildGameHudMarkup` can be deleted once nothing imports it). Add:

```ts
export class GameHudView {
  private readonly els: Record<keyof GameHudStrings, HTMLElement>;
  private last: Partial<GameHudStrings> = {};

  constructor(root: HTMLElement) {
    root.innerHTML = `
      <div class="game-console__header">
        <span class="game-console__title" data-hud="title"></span>
        <span class="game-console__badge" data-hud="badge"></span>
      </div>
      <div class="game-console__grid">
        <div><span>speed</span><strong data-hud="speed"></strong></div>
        <div><span>rpm</span><strong data-hud="rpm"></strong></div>
        <div><span>state</span><strong data-hud="state"></strong></div>
        <div><span>camera</span><strong data-hud="camera"></strong></div>
      </div>
      <div class="game-console__line" data-hud="primary"></div>
      <div class="game-console__line" data-hud="secondary"></div>
      <div class="game-console__line" data-hud="runway"></div>
    `;
    const pick = (key: string) => root.querySelector<HTMLElement>(`[data-hud="${key}"]`)!;
    this.els = {
      title: pick("title"),
      badge: pick("badge"),
      speed: pick("speed"),
      rpm: pick("rpm"),
      state: pick("state"),
      camera: pick("camera"),
      primary: pick("primary"),
      secondary: pick("secondary"),
      runway: pick("runway"),
    };
  }

  update(model: GameHudModel): void {
    const next = buildGameHudStrings(model);
    for (const key of Object.keys(next) as Array<keyof GameHudStrings>) {
      if (this.last[key] !== next[key]) {
        this.els[key].textContent = next[key];
        this.last[key] = next[key];
      }
    }
  }
}
```

In `GameRuntime`: construct `this.hudView = new GameHudView(options.hudRoot)` in the constructor (after setting `hudRoot.className`) and replace the `innerHTML` assignment in `render()` with `this.hudView.update({...})`.

- [ ] **Step 4: Run tests + build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass.

- [ ] **Step 5: Visual check + commit**

`/?app=freeflight` and `/?app=drive`: HUD shows live telemetry identical to before.

```bash
git add src/sim/hud.ts src/sim/hud.test.ts src/game-runtime.ts
git commit -m "perf(hud): patch HUD text nodes on change instead of per-frame innerHTML"
```

---

### Task 5: Scripted flyby draw-per-step cadence (parity)

**Files:**

- Create: `src/frame-pacing.ts`, `src/frame-pacing.test.ts`
- Modify: `src/flight.ts:1480-1525` (mainLoop)
- Reference: `FLYBY2/flyby2/FLYBY.C` maneuver loops (DrawScreen → wait `PassedTime()` ≥ 0.02 → advance)

**Interfaces:**

- Produces: `planFrameSteps(accumulator: number, step: number, maxStepsPerFrame: number): { steps: number; remainder: number; overloaded: boolean }` — how many accepted slices fit, the leftover time, and whether the cap truncated (overload sheds excess time to avoid a death spiral).
- The browser loop then performs `steps` iterations of **draw-then-step** per RAF (draw, advance, draw, advance …), matching the original's draw-per-accepted-slice order. Multiple draws per RAF present only the last one — that is the physical browser limit; document it as the residual adaptation. `maxStepsPerFrame = 5`.

- [ ] **Step 1: Write the failing test**

`src/frame-pacing.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { planFrameSteps } from "./frame-pacing";

describe("planFrameSteps", () => {
  it("takes no step when a full slice has not elapsed", () => {
    expect(planFrameSteps(0.015, 0.02, 5)).toEqual({
      steps: 0,
      remainder: 0.015,
      overloaded: false,
    });
  });

  it("takes one step per accepted slice and keeps the remainder", () => {
    const plan = planFrameSteps(0.05, 0.02, 5);
    expect(plan.steps).toBe(2);
    expect(plan.remainder).toBeCloseTo(0.01, 10);
    expect(plan.overloaded).toBe(false);
  });

  it("caps runaway accumulation and sheds the excess", () => {
    const plan = planFrameSteps(1.0, 0.02, 5);
    expect(plan.steps).toBe(5);
    expect(plan.remainder).toBeLessThan(0.02);
    expect(plan.overloaded).toBe(true);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `bunx vitest run src/frame-pacing.test.ts`
Expected: FAIL — module not found.

- [ ] **Step 3: Implement**

`src/frame-pacing.ts`:

```ts
// FLYBY.C accepts one PassedTime() slice (>= 0.02s) at a time and draws after
// each accepted slice. planFrameSteps maps accumulated browser time onto that
// cadence, with a cap so a stalled tab does not spiral.
export function planFrameSteps(
  accumulator: number,
  step: number,
  maxStepsPerFrame: number
): { steps: number; remainder: number; overloaded: boolean } {
  const wanted = Math.floor(accumulator / step);
  const steps = Math.min(wanted, maxStepsPerFrame);
  const overloaded = wanted > maxStepsPerFrame;
  const remainder = overloaded ? accumulator % step : accumulator - steps * step;
  return { steps, remainder, overloaded };
}
```

In `flight.ts` `mainLoop`, replace the `timeAccumulator >= SIMULATION_STEP` block:

```ts
const plan = planFrameSteps(timeAccumulator, SIMULATION_STEP, MAX_STEPS_PER_FRAME);
if (plan.steps > 0) {
  updateDebugOverlay(state, timeAccumulator);
  for (let i = 0; i < plan.steps && !state.quitFlag; i++) {
    drawScreen(state, renderer); // draw the current state, then advance — FLYBY.C order
    stepSimulation(state, SIMULATION_STEP);
  }
  timeAccumulator = plan.remainder;
}
```

with `const MAX_STEPS_PER_FRAME = 5;` next to `SIMULATION_STEP`. Note the order change: the original draws the state _then_ advances, which the previous code only did once per batch.

- [ ] **Step 4: Run tests + build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass.

- [ ] **Step 5: Parity capture + spec note + commit**

Capture a deterministic frame before/after (`bun run capture:parity -- 'http://127.0.0.1:<port>/?seed=1&scenario=runway&map=airport' ...`) — single-step frames must be identical. Update `spec/validation-report.md` finding 9 / the fixed-step parity row: cadence now draws per accepted slice; residual adaptation is that only the last draw in an overloaded RAF is presented.

```bash
git add src/frame-pacing.ts src/frame-pacing.test.ts src/flight.ts spec/validation-report.md
git commit -m "feat(flight): draw per accepted simulation slice to match FLYBY.C cadence"
```

---

## Track B — Simulation

### Task 6: Extract pure vehicle physics into src/sim/physics/

**Files:**

- Create: `src/sim/physics/aircraft-physics.ts`, `src/sim/physics/aircraft-physics.test.ts`, `src/sim/physics/car-physics.ts`, `src/sim/physics/car-physics.test.ts`
- Modify: `src/game-runtime.ts` (stepAircraft/stepCar bodies move out; vec helpers move with them)

**Interfaces:**

- Produces:

```ts
// aircraft-physics.ts
export interface PhysicsWorld {
  sampleGround(p: Vec3): { hit: boolean; height: number };
  resolveObstacle(from: Vec3, to: Vec3, clearance: number): { position: Vec3; blocked: boolean };
}
export function stepAircraftPhysics(
  vehicle: VehicleState,
  command: VehicleCommand,
  dt: number,
  world: PhysicsWorld
): void; // mutates vehicle, same as today

// car-physics.ts
export function stepCarPhysics(
  vehicle: VehicleState,
  command: VehicleCommand,
  dt: number,
  world: PhysicsWorld
): void;
```

- Shared math helpers currently private to `game-runtime.ts` (`clamp`, `lerp`, `expDamp`, `addVec3`, `mulVec3`, `dotVec3`, `lengthVec3`, `normalizeVec3`, `transformDirection`, `flattenXZ`, `localVelocity`, `degreesToAngle16`, `lerpAngle16`) move to `src/sim/physics/physics-math.ts` and are exported; `game-runtime.ts` re-imports the ones it still needs (`lerpVec3`, `lerpAngle16` for interpolation).
- `GameRuntime.step` becomes: build `PhysicsWorld` from `this.worldQuery` (obstacle resolution wraps the current `resolveObstacleCollision` logic including the velocity damping), call the right step function, then update the camera as today.
- This is a **pure move**: behavior must be identical. No tuning changes in this task.

- [ ] **Step 1: Write the failing tests (characterization)**

`src/sim/physics/aircraft-physics.test.ts` — build a minimal `VehicleState` fixture via `createInitialVehicleState` if convenient, or a hand-rolled literal matching `types.ts`. Use a flat world stub:

```ts
const flatWorld: PhysicsWorld = {
  sampleGround: () => ({ hit: true, height: 0 }),
  resolveObstacle: (_from, to) => ({ position: to, blocked: false }),
};

describe("stepAircraftPhysics", () => {
  it("full throttle accelerates a level aircraft forward", () => {
    const v = airborneAircraftFixture(); // heading 0, alt 300, velocity 60 m/s along +z
    const before = v.linearVelocity.z;
    for (let i = 0; i < 120; i++) {
      stepAircraftPhysics(
        v,
        { throttle: 1, pitch: 0, roll: 0, yaw: 0, brake: 0, boost: 0, steer: 0, handbrake: 0 },
        1 / 120,
        flatWorld
      );
    }
    expect(v.linearVelocity.z).toBeGreaterThan(before);
  });

  it("clamps to the ground floor and zeroes sink rate when grounded", () => {
    const v = airborneAircraftFixture();
    v.position.y = 5;
    v.linearVelocity = { x: 0, y: -30, z: 60 };
    stepAircraftPhysics(v, idleCommand(), 1 / 120, flatWorld);
    expect(v.position.y).toBe(6);
    expect(v.linearVelocity.y).toBe(0);
    expect(v.grounded).toBe(true);
  });
});
```

Match `VehicleCommand`'s exact field list from `src/types.ts`. Add one analogous characterization test for the car (`stepCarPhysics` drives forward under throttle on flat ground).

- [ ] **Step 2: Run tests to verify they fail**

Run: `bunx vitest run src/sim/physics/`
Expected: FAIL — modules not found.

- [ ] **Step 3: Move the code**

Copy `stepAircraft` / `stepCar` / `resolveObstacleCollision` bodies from `game-runtime.ts` into the new modules verbatim, replacing `this.vehicle` with the `vehicle` parameter, `this.worldQuery.sampleGround` with `world.sampleGround`, and the obstacle call with `world.resolveObstacle` (which returns the damped-velocity result; keep the exact 0.18/0.1 damping inside the world adapter in `game-runtime.ts` OR move it into the physics module — pick moving the damping into the physics module and have `resolveObstacle` return the raw hit, whichever keeps `game-runtime.ts` thinnest; document the choice in the commit). Delete the moved private methods and helper functions from `game-runtime.ts`.

- [ ] **Step 4: Run tests + build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass.

- [ ] **Step 5: Behavior check + commit**

Fly `/?app=freeflight&spawn=runway` and drive `/?app=drive`; handling must feel identical (same constants, same order of operations).

```bash
git add src/sim/physics/ src/game-runtime.ts
git commit -m "refactor(sim): extract aircraft/car physics into pure sim/physics modules"
```

---

### Task 7: Body-rate attitude integration (enable loops and correct banked turns)

**Files:**

- Create: `src/sim/physics/attitude.ts`, `src/sim/physics/attitude.test.ts`
- Modify: `src/sim/physics/aircraft-physics.ts` (replace Euler-rate integration at the code moved from game-runtime.ts:296-304)
- Reference: `src/math.ts` (`makeTrigonomy`, `rotFastLtoG`, `vectorToAngle`), `src/input.ts` (`wrapAngle16`)

**Interfaces:**

- Produces: `integrateBodyRates(attitude: Attitude, yawRateDeg: number, pitchRateDeg: number, rollRateDeg: number, dt: number): Attitude` — rotates the aircraft's orthonormal basis by body-axis angular increments and converts back to angle16 `h/p/b`. Angle16 convention: `0x10000` per revolution, `sin16/cos16` from `src/math.ts`.
- Algorithm: build world-space `forward`/`up`/`right` from `attitude` via `makeTrigonomy` + `rotFastLtoG` of the unit axes; apply Rodrigues rotations — yaw about `up`, pitch about `right`, roll about `forward` (small angles, order-insensitive at 1/120 step); re-orthonormalize (`forward` normalized, `up = normalize(up - forward·(up⋅forward))`); recover `h`,`p` from `forward` via `vectorToAngle`, and `b` from where the rotated `up` lands relative to the unbanked frame: `b = atan2(up ⋅ rightNoBank, up ⋅ upNoBank)` where `rightNoBank`/`upNoBank` come from `makeTrigonomy({h, p, b: 0})`.
- The aircraft pitch clamp (`clampCameraPitch` applied to vehicle attitude) is **removed** — full loops become possible. `clampCameraPitch` remains in use for camera trim only.

- [ ] **Step 1: Write the failing tests**

`src/sim/physics/attitude.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { integrateBodyRates } from "./attitude";

const DEG = 0x10000 / 360;
const level = () => ({ h: 0, p: 0, b: 0 });

function wrapDelta(a: number, b: number): number {
  let d = (a - b) & 0xffff;
  if (d > 0x8000) d -= 0x10000;
  return d;
}

describe("integrateBodyRates", () => {
  it("pure pitch from level raises pitch without heading or bank drift", () => {
    let a = level();
    for (let i = 0; i < 120; i++) a = integrateBodyRates(a, 0, 45, 0, 1 / 120);
    expect(Math.abs(wrapDelta(a.p, Math.round(45 * DEG)))).toBeLessThan(DEG); // within 1 degree
    expect(Math.abs(wrapDelta(a.h, 0))).toBeLessThan(DEG);
    expect(Math.abs(wrapDelta(a.b, 0))).toBeLessThan(DEG);
  });

  it("completes a full loop and returns near level", () => {
    let a = level();
    const steps = 480; // 4 seconds at 90 deg/s = 360 degrees
    for (let i = 0; i < steps; i++) a = integrateBodyRates(a, 0, 90, 0, 1 / 120);
    expect(Math.abs(wrapDelta(a.p, 0))).toBeLessThan(2 * DEG);
    expect(Math.abs(wrapDelta(a.b, 0))).toBeLessThan(2 * DEG);
  });

  it("body yaw at 90 degrees bank changes world pitch, not heading", () => {
    let a = { h: 0, p: 0, b: Math.round(90 * DEG) };
    for (let i = 0; i < 120; i++) a = integrateBodyRates(a, 30, 0, 0, 1 / 120);
    // yawing about the body up-axis while banked 90 deg pitches the nose in world terms
    expect(Math.abs(wrapDelta(a.p, 0))).toBeGreaterThan(10 * DEG);
  });
});
```

Verify the sign conventions against `src/math.ts` (`vectorToAngle`, `makeTrigonomy`) while implementing; if the engine's positive-pitch or positive-bank sense is opposite, flip the test expectations to the engine's convention rather than forcing this one — the invariants (no drift, loop closure, bank/yaw coupling) are what matter.

- [ ] **Step 2: Run tests to verify they fail**

Run: `bunx vitest run src/sim/physics/attitude.test.ts`
Expected: FAIL — module not found.

- [ ] **Step 3: Implement**

`src/sim/physics/attitude.ts`:

```ts
import type { Attitude, Vec3 } from "../../types";
import { makeTrigonomy, rotFastLtoG, vec3, vectorToAngle } from "../../math";

const RAD_PER_DEG = Math.PI / 180;

function rotateAbout(v: Vec3, axis: Vec3, angleRad: number): Vec3 {
  // Rodrigues rotation
  const c = Math.cos(angleRad);
  const s = Math.sin(angleRad);
  const dot = v.x * axis.x + v.y * axis.y + v.z * axis.z;
  return {
    x: v.x * c + (axis.y * v.z - axis.z * v.y) * s + axis.x * dot * (1 - c),
    y: v.y * c + (axis.z * v.x - axis.x * v.z) * s + axis.y * dot * (1 - c),
    z: v.z * c + (axis.x * v.y - axis.y * v.x) * s + axis.z * dot * (1 - c),
  };
}

function normalize(v: Vec3): Vec3 {
  const l = Math.hypot(v.x, v.y, v.z) || 1;
  return { x: v.x / l, y: v.y / l, z: v.z / l };
}

export function integrateBodyRates(
  attitude: Attitude,
  yawRateDeg: number,
  pitchRateDeg: number,
  rollRateDeg: number,
  dt: number
): Attitude {
  const trig = makeTrigonomy(attitude);
  const forward = vec3(0, 0, 0);
  const up = vec3(0, 0, 0);
  const right = vec3(0, 0, 0);
  rotFastLtoG(forward, vec3(0, 0, 1), trig);
  rotFastLtoG(up, vec3(0, 1, 0), trig);
  rotFastLtoG(right, vec3(1, 0, 0), trig);

  let f = forward;
  let u = up;
  const yaw = yawRateDeg * RAD_PER_DEG * dt;
  const pitch = pitchRateDeg * RAD_PER_DEG * dt;
  const roll = rollRateDeg * RAD_PER_DEG * dt;
  if (yaw !== 0) {
    f = rotateAbout(f, u, yaw);
  }
  if (pitch !== 0) {
    const r = normalize(right);
    f = rotateAbout(f, r, pitch);
    u = rotateAbout(u, r, pitch);
  }
  if (roll !== 0) {
    u = rotateAbout(u, normalize(f), roll);
  }

  f = normalize(f);
  const fu = u.x * f.x + u.y * f.y + u.z * f.z;
  u = normalize({ x: u.x - f.x * fu, y: u.y - f.y * fu, z: u.z - f.z * fu });

  const hp = { h: 0, p: 0 };
  vectorToAngle(hp, f);
  const noBank = makeTrigonomy({ h: hp.h, p: hp.p, b: 0 });
  const upNoBank = vec3(0, 0, 0);
  const rightNoBank = vec3(0, 0, 0);
  rotFastLtoG(upNoBank, vec3(0, 1, 0), noBank);
  rotFastLtoG(rightNoBank, vec3(1, 0, 0), noBank);
  const bank = Math.atan2(
    -(u.x * rightNoBank.x + u.y * rightNoBank.y + u.z * rightNoBank.z),
    u.x * upNoBank.x + u.y * upNoBank.y + u.z * upNoBank.z
  );
  return { h: hp.h, p: hp.p, b: Math.round((bank / (2 * Math.PI)) * 0x10000) & 0xffff };
}
```

Check `vectorToAngle`'s actual signature/output shape in `src/math.ts` and the pitch/yaw sign conventions; adjust signs (including the bank `atan2` argument signs) until the Step 1 invariants pass. Then in `aircraft-physics.ts`, replace the three `wrapAngle16`/`clampCameraPitch` attitude lines with:

```ts
const next = integrateBodyRates(
  this.vehicle.attitude, // now `vehicle.attitude`
  vehicle.angularVelocity.x,
  vehicle.angularVelocity.y,
  vehicle.angularVelocity.z,
  dt
);
vehicle.attitude.h = next.h;
vehicle.attitude.p = next.p;
vehicle.attitude.b = next.b;
```

- [ ] **Step 4: Run tests + build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass, including Task 6's characterization tests (the throttle and ground tests don't involve rotation; if any rotation-dependent characterization test breaks, update it to the new, correct kinematics and say so in the commit).

- [ ] **Step 5: Flight check + commit**

`/?app=freeflight&spawn=airborne`: fly a full loop (sustained pitch input) — the aircraft must go over the top without snapping; roll to 90° bank and pull — the nose must track around the horizon (turn), not skid heading-only.

```bash
git add src/sim/physics/attitude.ts src/sim/physics/attitude.test.ts src/sim/physics/aircraft-physics.ts
git commit -m "feat(sim): body-rate attitude integration; aircraft can loop and turn correctly when banked"
```

---

### Task 8: Touchdown classification and crash/recovery flow

**Files:**

- Create: `src/sim/physics/touchdown.ts`, `src/sim/physics/touchdown.test.ts`
- Modify: `src/types.ts` (VehicleState gains `condition: "ok" | "crashed"`), `src/sim/physics/aircraft-physics.ts` (ground contact block), `src/sim/scenario.ts` (initialize `condition: "ok"`), `src/game-runtime.ts` (freeze + reset on crash), `src/sim/hud.ts` (state string shows `crashed`)

**Interfaces:**

- Produces:

```ts
// touchdown.ts
export interface TouchdownInput {
  sinkRate: number; // m/s downward, positive = descending
  groundSpeed: number; // m/s
  bankDeg: number; // absolute bank at contact
  pitchDeg: number; // signed pitch at contact
  onRunway: boolean;
}
export type TouchdownResult = "landed" | "crashed";
export function classifyTouchdown(input: TouchdownInput): TouchdownResult;
```

Rules (simcade, per spec/11): crash when `sinkRate > 8`, or `bankDeg > 25`, or `pitchDeg < -12` (nose-first), or (`!onRunway` and `groundSpeed > 30`); otherwise landed.

- `stepAircraftPhysics` calls `classifyTouchdown` on the frame the aircraft transitions air→ground (previous `grounded === false`, new contact true), using `sinkRate = -linearVelocity.y` before the clamp, bank/pitch converted from angle16 (`deg = wrapped16 / (0x10000/360)`, wrapped to ±180), and `onRunway` supplied by the world adapter (`PhysicsWorld` gains `isOnRunway(p: Vec3): boolean`, implemented in `game-runtime.ts` via `worldQuery.describeRunwayState(p, heading).runway !== null` or the cheaper region query if one exists in `world-query.ts` — check that file and use the least-cost call). On `"crashed"`: set `vehicle.condition = "crashed"` and zero linear/angular velocity.
- `GameRuntime`: when `vehicle.condition === "crashed"`, skip physics stepping (vehicle stays put), HUD state shows `crashed — press R`; the existing `R` reset path (game-runtime.ts:236-245) already rebuilds the vehicle and clears the state.

- [ ] **Step 1: Write the failing classifier tests**

`src/sim/physics/touchdown.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { classifyTouchdown } from "./touchdown";

const gentle = {
  sinkRate: 2,
  groundSpeed: 45,
  bankDeg: 3,
  pitchDeg: 4,
  onRunway: true,
};

describe("classifyTouchdown", () => {
  it("accepts a gentle on-runway touchdown", () => {
    expect(classifyTouchdown(gentle)).toBe("landed");
  });
  it("crashes on hard sink rate", () => {
    expect(classifyTouchdown({ ...gentle, sinkRate: 9 })).toBe("crashed");
  });
  it("crashes on excessive bank", () => {
    expect(classifyTouchdown({ ...gentle, bankDeg: 30 })).toBe("crashed");
  });
  it("crashes nose-first", () => {
    expect(classifyTouchdown({ ...gentle, pitchDeg: -15 })).toBe("crashed");
  });
  it("crashes fast off-runway, allows slow off-runway", () => {
    expect(classifyTouchdown({ ...gentle, onRunway: false, groundSpeed: 40 })).toBe("crashed");
    expect(classifyTouchdown({ ...gentle, onRunway: false, groundSpeed: 20 })).toBe("landed");
  });
});
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `bunx vitest run src/sim/physics/touchdown.test.ts`
Expected: FAIL — module not found.

- [ ] **Step 3: Implement classifier**

```ts
export function classifyTouchdown(input: TouchdownInput): TouchdownResult {
  if (input.sinkRate > 8) return "crashed";
  if (input.bankDeg > 25) return "crashed";
  if (input.pitchDeg < -12) return "crashed";
  if (!input.onRunway && input.groundSpeed > 30) return "crashed";
  return "landed";
}
```

- [ ] **Step 4: Wire into aircraft physics and runtime**

Add `condition` to `VehicleState` in `types.ts` (initialize `"ok"` in `createInitialVehicleState` in `src/sim/scenario.ts`). In `stepAircraftPhysics`'s ground block, detect the air→ground transition and apply the interface contract above. In `GameRuntime.step`, early-return (after camera update) when crashed. In `sim/hud.ts`, `state` string becomes `"crashed — press R"` when `vehicle.condition === "crashed"` (extend the Task 4 test with one case). Add an aircraft-physics test: a steep dive into flat ground sets `condition = "crashed"` and zeroes velocity; a gentle descent leaves `condition = "ok"`.

- [ ] **Step 5: Run tests + build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass.

- [ ] **Step 6: Flight check + commit**

`/?app=freeflight&spawn=approach`: land gently → keeps rolling; dive in → HUD shows crashed, aircraft freezes, `R` resets.

```bash
git add src/sim/physics/touchdown.ts src/sim/physics/touchdown.test.ts src/sim/physics/aircraft-physics.ts src/sim/scenario.ts src/sim/hud.ts src/sim/hud.test.ts src/game-runtime.ts src/types.ts
git commit -m "feat(sim): touchdown classification with crash state and R-reset recovery"
```

---

### Task 9: Multi-actor simulation snapshots

**Files:**

- Modify: `src/game-runtime.ts` (actor list instead of single `actor`/`vehicle`), `src/sim/runtime.ts` (expose the runtime type), `src/sim/scenario.ts` if spawn helpers need a position offset parameter
- Test: extend `src/sim/physics/aircraft-physics.test.ts`

**Interfaces:**

- Produces: `GameRuntime` holds `private actors: SimActor[]` where `SimActor = { vehicle: VehicleState; previousPose: PosAtt; snapshot: DynamicActorSnapshot }`, with `actors[0]` as the player (input-driven; camera follows it). `addTrafficActor(spec: VehicleSpec, asset: ModelAsset, state: VehicleState): void` appends a non-player actor stepped with a neutral command (`{ throttle: number }` sustained cruise for aircraft) each fixed step. `buildSnapshot` maps all actors into `dynamicActors`.
- No UI for spawning traffic in this task (YAGNI) — the API plus one automated test proves the runtime is multi-actor; scenario wiring comes with later spec/11 phases.

- [ ] **Step 1: Write the failing test**

Extend `src/sim/physics/aircraft-physics.test.ts` (pure-physics proof that two states step independently — the runtime part is structural):

```ts
it("two aircraft step independently through the same pure function", () => {
  const a = airborneAircraftFixture();
  const b = airborneAircraftFixture();
  b.position.x += 200;
  stepAircraftPhysics(a, fullThrottle(), 1 / 120, flatWorld);
  stepAircraftPhysics(b, idleCommand(), 1 / 120, flatWorld);
  expect(a.position.x).not.toBe(b.position.x);
  expect(a.throttle).not.toBe(b.throttle);
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `bunx vitest run src/sim/physics/aircraft-physics.test.ts`
Expected: FAIL only if fixtures are missing; if it passes immediately (Task 6 made physics pure), that's acceptable — proceed to the structural refactor with the test as a regression guard.

- [ ] **Step 3: Refactor GameRuntime to an actor list**

Replace the single `vehicle` / `previousPose` / `actor` fields with `actors: SimActor[]`, initialized with the player. `step()` iterates actors: index 0 samples `gameplayInput`, others use their neutral command; each actor's physics runs through the Task 6 pure functions with its own state. `interpolatedTransform(alpha)` becomes per-actor. `buildSnapshot` returns `dynamicActors: this.actors.map((a) => a.snapshot)` with per-actor interpolated transforms. Camera, HUD, crash handling, and reset continue to reference `this.actors[0]`.

- [ ] **Step 4: Run tests + build**

Run: `bunx vitest run` then `bun run lint && bun run build`
Expected: all pass; `/?app=freeflight` and `/?app=drive` behave exactly as before (one actor).

- [ ] **Step 5: Commit**

```bash
git add src/game-runtime.ts src/sim/runtime.ts src/sim/scenario.ts src/sim/physics/aircraft-physics.test.ts
git commit -m "refactor(sim): GameRuntime owns an actor list; snapshots support multiple dynamic actors"
```

---

### Task 10: Documentation sweep

**Files:**

- Modify: `spec/validation-report.md`, `spec/10-implementation-plan.md`, `spec/11-simulator-plan.md`, `README.md` (only if user-visible behavior changed)

- [ ] **Step 1: Update validation report**

Refresh the stale findings: finding 4 (per-frame CPU rebuild) and finding 5 (unused GPU aircraft buffers) are already fixed in the tree and should be moved to the "resolved" narrative; add the LOD restoration (Task 3), uniform/staging churn removal (Tasks 1–2), and cadence change (Task 5) with fresh capture evidence. Re-run:

```bash
bun run capture:parity -- 'http://127.0.0.1:<port>/?seed=1&scenario=runway&map=airport' /tmp/flyby-post-plan.png
```

and record the date + observed state honestly (AGENTS.md: no parity claims without capture evidence).

- [ ] **Step 2: Update simulator plan status**

In `spec/11-simulator-plan.md`, mark Phase 1 items delivered by Tasks 6–9 (subsystem physics extraction, multi-actor snapshots) and Phase 2 items delivered by Tasks 7–8 (loop-capable handling, crash/recovery flow); list what remains (cockpit camera polish, gamepad-first input audit, data-driven fleet growth).

- [ ] **Step 3: Commit**

```bash
git add spec/ README.md
git commit -m "docs: refresh validation report and simulator plan after rendering/sim improvements"
```

---

## Deliberately Out of Scope (YAGNI for this plan)

- Frustum culling and indexed/instanced drawing — measure after Tasks 1–3; the scenes are small and LOD chunking may already suffice.
- Quaternion refactor of the whole engine — `integrateBodyRates` keeps angle16 at the interface, matching the existing math layer.
- Combat/airshow hooks (spec/11 Phases 4–5), replay recording, scoring.
- Original ground/sky parity tier (validation-report "browser adaptation" track) — separate parity effort with its own capture criteria.
- devicePixelRatio-aware canvas sizing — `main.ts:949` already routes resizes through `renderer.resize`; revisit only if blurriness is reported.
