# AGENTS.md

## Purpose

A Rust port of the original Windows `FLYBY2` programs whose C sources live in
[`FLYBY2/`](./FLYBY2) (gitignored; keep a local copy): the screensaver
(`flyby2_s/flyby2_s.c` + `impulse_win32scsv` + Aurora) and the standalone app
(`flyby2/FLYBY.C` + `ASMOKE.C`) in its DIB (`FLYBY2.exe`) and OpenGL
(`FLYBY2GL.exe`) builds.
Targets: web (wasm, primary), macOS, Linux, Windows.

The project has two layers with different rules:

- **The port** (`src/flyby.rs`, `src/impulse/`, `src/aurora/`): the original
  show, kept at behaviour parity ("Classic" mode, `sim_mode classic`).  It
  is the reference and the golden tests guard it.  Prefer source-faithful
  fixes over aesthetic rewrites: the port mirrors the C code expression for
  expression, including its quirks; do not "clean up" arithmetic,
  comparison order, float/long storage or loop structure without
  re-running the parity checks.
- **The engine and simulator** (`src/engine/`, `src/sim/`, `src/gpu/`,
  `src/audio/`, `src/ui/`): a game engine built around the port — flight
  physics, AI pilots and air shows, player flight, cameras, audio, the GPU
  renderer.  Feature work belongs here.  It may read the port's state and
  reuse its assets and drawing code, but must not change what Classic mode
  does with default settings.

## Key commands

- `cargo build --release` / `cargo run --release -- [--size WxH] [--seed N|time]`
- `cargo test --release` – unit tests, asset loading, golden frames from the
  original C code (`tests/golden_frames.txt`).
- `cargo fmt` and `cargo clippy --release --all-targets` – keep both clean.
- `./scripts/build-web.sh` – build `web/pkg` (needs `wasm-bindgen-cli`
  0.2.130) and, with a nightly toolchain + `rust-src`, the threaded
  `web/pkg-mt`; serve `web/` statically, or with `scripts/serve-web.py`
  (COOP/COEP) to get the threaded build (`?threads=0` opts out).  `?gpu=webgl` / `?gpu=0` force the
  WebGL2 / 2D-canvas paths, `?worker=0` the main-thread loop (otherwise it
  runs in `web/worker.js`; `web/runtime.js` is shared).  Headless Chrome's
  `--virtual-time-budget` does not wait for workers; drive it over the
  DevTools protocol with real waits instead.
- `tools/ref/build.sh` – build the original C sources into a reference binary.
- `tools/ref/compare.sh SEED FRAMES [WxH] [STEP_MS]` – pixel-compare the
  screensaver port vs the original.
- `tools/ref/compare_app.sh SEED FRAMES [WxH] [STEP_MS] [KEYS] [DATA_DIR] [TS]`
  – the same for `FLYBY2.exe`, including TIFF renders (KEYS like `100:84` =
  T after 100 frames).
- `tools/ref/compare_gl.sh SEED FRAMES [WxH] [STEP_MS] [KEYS]` – `FLYBY2GL.exe`
  vs the original drawing through macOS OpenGL (lines may differ slightly).
- `tools/ref/golden.sh` – regenerate the golden hashes (only when the reference
  harness itself changes).
- `python3 -I tools/extract_original.py FLYBY2` – regenerate `assets/` and
  `src/impulse/tables.rs` from the original sources.
- `cargo run --release -- [--smoke S] [--timescale X] [--exec CMDS]` – the
  app (the screensaver in the engine shell); `--frames N --shot --dump F`
  captures the presented frame with menus/overlays for UI checks (add
  `--gpu` for the GPU renderer, rendered offscreen); `--app
  standalone|standalone-gl` runs the ported `FLYBY2.exe`/`FLYBY2GL.exe` for
  validation only (no web page exposes them); `--bench SECS` prints
  frame-time statistics (vsync off unless `FLYBY_BENCH_VSYNC=1`; web:
  `?bench=SECS`); `--screensaver` (or `/s`,
  `/c`, `/p` as a Windows `.scr`) runs fullscreen on every monitor.

## Source map

See the table in [`README.md`](./README.md).  Entry points: `src/flyby.rs`
(program flow), `src/impulse/gfx.rs` (3D pipeline), `src/impulse/raster.rs`
(screensaver 2D back end), `src/web.rs` (wasm exports), `src/main.rs`
(native; the app is `src/native/`: `args.rs`, `keys.rs`, `host.rs` window
and event loop, `drivers.rs` engine / raw program), `src/impulse/render.rs` (T key TIFF renderer).

The engine shell (not part of the port) lives in `src/engine/` (cvars,
commands (`commands.rs`), glTF model import (`model.rs`), binds, sim clock, game modes and cameras
(`game.rs`), presentation/post-processing, menus, console and HUD
(`shell/`)) and `src/ui/` (software painter, glyph cache, VGUI-style
widgets).  The simulator is `src/sim/` (`math.rs` vectors and frames,
`fdm.rs` flight model and airframes, `pilot.rs` manoeuvre DSL and
autopilot, `world.rs` fixed-step world, `terrain.rs` the mountains' height
field, `camera.rs` camera rig); sound is
`src/audio/` (the mix is pure data; `native.rs` plays it with cpal, the
web page with WebAudio).  It
must only draw on the presented copy of the frame and must leave the ported
code's default behaviour unchanged; new options go in as cvars
(`src/engine/cvar.rs`) so the console, config file, options dialog and
bindings all see them.

The GPU renderer (`src/gpu/`) is also an engine addition (WGSL in
`src/gpu/shaders/`, reloaded live by `r_reload_shaders` natively; image
tests in `tests/gpu.rs` against `tests/gpu_ref/`, rewritten with
`FLYBY_BLESS=1` after a deliberate change): `scene.rs` turns
`FlyBy::scene_parts()` into world-space vertex lists (CPU, unit-tested),
`scene_renderer/` draws them with wgpu (`targets.rs` render targets,
`post.rs` the post-processing chain), `shadow.rs` the cascaded shadow
maps, `terrain.rs` the mountain clipmap mesh, `mod.rs` owns the
device/surface, uploads and the UI-overlay composite.  It never changes simulation state;
the software renderer remains the reference.

Threads: `src/par.rs` (`rows_mut`) is the only place work is spread over
rayon (feature `threads`, default natively; `wasm-threads` for the browser).
Use it only for row-independent stages so output stays identical; keep the
ported rasteriser single-threaded.

## Working rules

- Do not claim parity unless `cargo test --release` passes and, for rendering
  or timing changes, `tools/ref/compare.sh` shows `identical` on a spread of
  seeds, sizes and clock steps.
- When behaviour or a deviation changes, update
  [`docs/PARITY.md`](./docs/PARITY.md).
- All transcendental math goes through the `libm` crate (never `f64::sin`
  etc.) so every target renders identically.
- Treat browser/desktop-specific behaviour as an adaptation and document it.
- After building Rust code, `cargo clean` (and remove `tools/ref/build`) before
  finishing unless more iteration is expected right away.

## Sensitive areas

- Timing: `PassedTime` reads `clock()` exactly where the C code does; the
  state machine in `FlyBy::frame` must keep the order *append (turn only) →
  draw → passed time → proceed → maneuver update*.
- Scratch memory: every `BiPushTmpStack`/`BiGetTmpStack` in the original has a
  matching `tmp.push`/`tmp.get`; keep them in step when editing draw code.
- Ground/sky, PC2 vs PLT (overwrite vs inserted), and the smoke tip walks are
  easy to break subtly; the golden test catches most regressions.
