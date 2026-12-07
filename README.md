# FLYBY2 — Rust port

A source-faithful Rust port of **FLYBY2**, the Windows airshow programs by
Soji Yamakawa (CaptainYS), built on his *Blue Impulse* 3D library and *Aurora*
helpers.  One code base runs in the browser (WebAssembly + canvas) and as a
native desktop app on macOS, Linux and Windows.

The app is the **screensaver** (`flyby2_s.scr`) running inside a small game
engine shell styled after Source's VGUI (Half-Life 2 era):

* two renderers: a **GPU renderer** (`wgpu`: WebGPU or WebGL2 in the
  browser, Metal / Vulkan / DX12 natively) with a depth buffer, 4× MSAA,
  smooth shading on the models' rounded vertices, specular highlights, a
  sky gradient with sun glow, distance fog, a noise-textured ground,
  translucent fading smoke, aircraft shadows, bloom, HDR lighting with
  filmic (ACES) tone mapping and exposure, procedural asphalt / worn paint
  on the runway and concrete on the buildings, and camera-lens effects
  (autofocus bokeh depth of field, chromatic aberration); and the **original
  software renderer**, ported bit-for-bit, which stays the parity
  reference and the fallback (`r_renderer software`, `?renderer=software`,
  R key);

* a **main menu** over the live flight (Esc), an **options dialog** with
  Video / Effects / Simulation / HUD / Keyboard tabs, and a **developer
  console** (`` ` ``) with completion and history;
* every option is a **console variable** (`cl_showfps 1`, `smoke_style wire`,
  `host_timescale 2`, …), keys are **bindable** (`bind K "toggle
  r_drawsmoke"`), and settings persist as a config file of commands;
* **enhanced mode** (`enhanced`, E key, `--enhanced`, `?enhanced=1`): 2×
  supersampling, 32-bit colour and a fractional-millisecond simulation
  clock for smoother motion on high-refresh displays;
* **graphics options**: render resolution scale with nearest or
  bilinear upscaling, supersampling anti-aliasing (2×–4×), 32-bit colour
  (the original framebuffer is 16-bit 5:5:5), frame-rate limit, brightness/contrast, colour grading,
  vignette, scanlines, and toggles for sky, airfield, grid, aircraft, smoke
  and vapour;
* **simulation controls**: smoke style (ribbon as shipped, solid, wire,
  trail), simulation speed, pause, skip show, new flight (reseed), and the
  standalone app's **T** key, which renders the scene with its z-buffered,
  per-pixel-lit renderer to a 640×480 TIFF;
* **overlays**: FPS counter, a performance graph (frame time split into
  simulation + 3D, post-processing and UI), HL2-style telemetry HUD and key
  hints.

The 3D frame is still exactly the original renderer's: overlays are drawn on
the presented copy, and with the default settings (and the menu closed) the
presented frame is the shipped screensaver's.

### Default keys

| Key | Action | Key | Action |
| --- | --- | --- | --- |
| Esc | main menu | `` ` `` | developer console |
| T | render TIFF | P | pause |
| N | next show | F5 | new flight |
| F | FPS counter | G | performance graph |
| H | telemetry HUD | C / 1–4 | smoke style |
| K | smoke on/off | V | vapour trails |
| − / = / Backspace | slower / faster / normal speed | M | colour grading |
| L | scanlines | | |

All of these are rebindable on Options › Keyboard or with `bind`.  The standalone programs (`FLYBY2.exe` and its OpenGL build
`FLYBY2GL.exe`) are ported in full as well and verified against the
original, but are only exposed for validation (`--app standalone|standalone-gl`).

The goal is behaviour parity with the original C code, not a remake: the port
reproduces the original software renderer down to its polygon-fill DDA, its
16-bit colour quantisation, its depth-sort tree, the Microsoft C `rand()`
sequence and even its fixed scratch-memory budget.  Frames — and the TIFF files
the standalone app renders — are checked **bit-for-bit** against the original C
sources compiled on the same machine (see [Parity](#parity)).

## Running

### Web

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked   # once
rustup toolchain install nightly --component rust-src         # once, for the threaded build
./scripts/build-web.sh          # web/pkg, and web/pkg-mt (threaded) when nightly is present
python3 scripts/serve-web.py    # serves web/ cross-origin isolated (needed for threads)
```

Open `http://localhost:8000/`.  T downloads `flyby.tif`; double-click toggles
fullscreen.  Settings are kept in `localStorage`.  URL options: `?seed=N` or
`?seed=time` (default 1, as shipped), `?smoke=ribbon|solid|wire|trail`,
`?timescale=X`, `?menu=0` (start flying), `?exec=cmd;cmd` (console commands),
`?config=0` (ignore stored settings), `?enhanced=1` (enhanced mode).  The
canvas is sized in device pixels, so on high-DPI screens the 3D view renders
at the display's native resolution.

The page uses WebGPU where available, otherwise WebGL2, otherwise the
software renderer in a 2D canvas (`?gpu=webgl` forces WebGL2, `?gpu=0` the
2D canvas).  Where the browser supports `OffscreenCanvas` the engine runs in
a web worker (`web/worker.js`) so the page never blocks; `?worker=0` keeps it
on the main thread, which is also the fallback.  On a cross-origin-isolated
page (COOP/COEP headers, as `scripts/serve-web.py` sends) the worker loads the
threaded build, which spreads the CPU image stages (supersample downsampling,
scaling, post-processing) over Web Workers with rayon; `?threads=0` opts out.
Any static server works without those headers, single-threaded.  `web/` is a static site; the only build step is
`wasm-bindgen`.

### Native (macOS / Linux / Windows)

```sh
cargo run --release -- [--size 1280x720] [--seed N|time] [--smoke solid] [--timescale 2] [--tiff NAME]
                       [--exec "cl_showfps 1; mat_vignette 1"] [--no-menu] [--no-config] [--enhanced]
```

T writes `flyby000.tif`, `flyby001.tif`, … (or `--tiff NAME`); Quit is on the
main menu (or `quit` in the console).  Settings are saved to
`~/.config/flyby2/config.cfg` (`%APPDATA%\flyby2\config.cfg` on Windows).  The
window is `winit` presenting through `wgpu` (Metal on macOS, Vulkan or GL on
Linux, DX12/Vulkan on Windows); Linux needs the usual X11 / Wayland
development packages (`libx11-dev libxkbcommon-dev libwayland-dev` on
Debian/Ubuntu).

### Screensaver mode

```sh
cargo run --release -- --screensaver        # fullscreen on every monitor, any input exits
```

Each monitor gets its own show (monitor *n* uses seed `seed + 7919·n`).
Settings come from the saved config and are never written back.  On Windows
the binary works as a real screensaver when renamed to `flyby2.scr`: it
understands `/s` (run), `/c` (opens the options dialog) and `/p` (preview,
not supported: exits).

Headless capture of a deterministic frame (fixed clock step) — the original
renderer's framebuffer, or with `--shot` the presented engine frame including
overlays and menus:

```sh
cargo run --release -- --seed 1 --frames 400 --dump frame.ppm [--step-ms 16] [--keys F:VK,...]
cargo run --release -- --frames 200 --shot --dump ui.ppm --exec "options 1; cl_showperf 2"
cargo run --release -- --frames 200 --shot --gpu --dump gpu.ppm     # GPU renderer, offscreen
```

Benchmark: `--bench SECS` runs the window uncapped (vsync off; set
`FLYBY_BENCH_VSYNC=1` to keep it) and prints frame-time statistics;
`FLYBY_GPU_TIMING=1` adds per-pass GPU timestamps (approximate on tiled
GPUs).  In the browser, `?bench=SECS` logs the same statistics to the
console.

## What is ported

| Original | Port |
| --- | --- |
| `flyby2_s/flyby2_s.c`, `flyby2/FLYBY.C` – show selection, maneuvers, `PassedTime`, `DrawScreen`, `LoadFile`, keys | `src/flyby.rs` |
| `flyby2_s/data.c` – the screensaver's embedded airport + 25 models | `assets/screensaver/*.txt` (extracted verbatim) |
| `binary/*.INF/FLD/SRF/PC2/TER` – the standalone app's data | `assets/standalone/` (copied verbatim), `src/vfs.rs` |
| `impulse/src/i3dg.c`, `i3dgobj.c`, `i3dgbbox.c` – insert/overwrite pipeline, z-sort tree, shading, ground/sky | `src/impulse/gfx.rs` |
| `impulse/src/winscsv/*`, `win32dib/*`, `win32ogl/iopengl.c`, `impulse/src/iscrn.c` – the three 2D back ends and screen clipping | `src/impulse/raster.rs`, `font.rs` |
| `impulse/src/irender.c`, `irendlnk.c`, `irendplg.c`, `irendtri.c`, `itiffile.c` – the T key's TIFF renderer | `src/impulse/render.rs` |
| `impulse/src/icalc.c`, `icalctab.c`, `itwist.c` | `src/impulse/calc.rs`, `tables.rs` |
| `impulse/src/imodel.c` – SRF models | `src/impulse/srf.rs` |
| `impulse/src/i2dpict.c` – PC2 pictures (runway, signal boards) | `src/impulse/pc2.rs` |
| `impulse/src/iterrain.c` – terrain mesh | `src/impulse/terrain.rs` |
| `aurora/src/afldfile.c`, `ashare.c`, `impulse/src/ifield.c` – fields (packed and file-based) | `src/impulse/field.rs` |
| `aurora/src/asmoke.c`, `flyby2/ASMOKE.C` – ribbon, wire, trail and solid smoke | `src/aurora/smoke.rs` |
| `impulse/src/iutil.c`, `skyhawk/SRC/args.c` – text parsing | `src/impulse/text.rs` |
| MSVC CRT `rand()`/`srand()` | `src/rng.rs` |
| *(engine addition)* cvars, binds, console, menus, HUD, post-processing | `src/engine/`, `src/ui/` |
| *(engine addition)* GPU renderer: scene builder, wgpu pipelines | `src/gpu/` |

Not ported: code none of the programs reaches (orthographic projection, net
smoke, EPS/VRML output, `BIACCEL3D` hardware 3D paths) and the standalone
app's Windows-only extras (the "Really Quit?" close confirmation and the
system-menu 256-colour mode); see `docs/PARITY.md`.

## Parity

`tools/ref/` builds the **original, unmodified C sources** from `FLYBY2/` into
reference binaries for all three programs: small fake Win32 headers stub GDI
onto a memory DIB so the real back ends run, `clock()` is made deterministic,
key presses and window sizes are scripted, the binaries are x86-64 (run under
Rosetta on Apple silicon) like the shipped x64 builds, and `sin`/`cos`/`tan`/
`atan`/`pow` come from the same `libm` crate the port uses.  The OpenGL build
draws through macOS's software OpenGL.

```sh
tools/ref/build.sh                                  # needs the original sources in ./FLYBY2
tools/ref/compare.sh SEED FRAMES [WxH] [STEP_MS]    # screensaver
tools/ref/compare_app.sh SEED FRAMES [WxH] [STEP_MS] [KEYS] [DATA_DIR] [TIMESCALE]   # FLYBY2.exe (+ TIFFs)
tools/ref/compare_gl.sh SEED FRAMES [WxH] [STEP_MS] [KEYS]                         # FLYBY2GL.exe
tools/ref/golden.sh                                 # regenerate tests/golden_frames.txt
cargo test --release                                # checks the golden frames (no FLYBY2 needed)
```

Status:

* **Screensaver and `FLYBY2.exe`: identical** in every comparison run —
  sizes from 320×200 to 1921×1080, clock steps from 1 ms to 50 ms, thousands of
  frames, all four smoke types, time scales, key sequences including X and T,
  and frames where the original runs out of scratch memory.  Every TIFF render
  compared is byte-identical.  The golden test covers 12 screensaver frames,
  11 app frames and 7 TIFF renders, and also passes on Linux and in wasm.
* The app's additions (T render, smoke style, time scale)
  reuse those verified code paths on the screensaver; the engine shell only
  draws on the presented copy of the frame, and `--dump` still captures the
  original renderer's framebuffer.
* **`FLYBY2GL.exe`**: polygons match OpenGL exactly; OpenGL leaves line
  rasterization partly to the implementation, and lines differ from Apple's
  software renderer in a few dozen pixels per frame (≈0.02%).

See [`docs/PARITY.md`](docs/PARITY.md) for every adaptation and the details
that cannot be verified from source alone.

## Repository layout

```
src/            the port (library + native binary + wasm entry points)
web/            static browser host
assets/         data extracted from FLYBY2 (+ original licence), UI font (Wine's Tahoma clone)
tests/          asset loading and golden-frame tests
tools/          extraction script and the C reference harness
docs/PARITY.md  parity notes and known deviations
```

## Licence

The original FLYBY2 sources and data are Copyright 2022 Soji Yamakawa and
distributed under the BSD 3-Clause licence reproduced in
[`assets/LICENSE-FLYBY2`](assets/LICENSE-FLYBY2).  This port is offered under
the same terms.  The UI font is a Latin subset of Wine's Tahoma replacement
(LGPL 2.1, [`assets/fonts/LICENSE-WineTahoma`](assets/fonts/LICENSE-WineTahoma)),
a metric-compatible stand-in for Microsoft Tahoma, which cannot be
redistributed.
