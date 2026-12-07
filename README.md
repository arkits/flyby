# FLYBY2 — Rust port

A source-faithful Rust port of **FLYBY2**, the Windows airshow programs by
Soji Yamakawa (CaptainYS), built on his *Blue Impulse* 3D library and *Aurora*
helpers.  One code base runs in the browser (WebAssembly + canvas) and as a
native desktop app on macOS, Linux and Windows.

The app is the **screensaver** (`flyby2_s.scr`) with the useful extras of the
standalone app (`FLYBY2.exe`) added:

* **T** renders the current scene with the standalone app's z-buffered,
  per-pixel-lit renderer and saves it as a 640×480 TIFF;
* a choice of **smoke style** (ribbon as shipped, or solid, wire, trail);
* a **time scale** (speed-up factor).

With no key pressed and the default options it is exactly the shipped
screensaver.  The standalone programs (`FLYBY2.exe` and its OpenGL build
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
./scripts/build-web.sh          # cargo build --target wasm32-unknown-unknown, copies web/flyby2.wasm
cd web && python3 -m http.server 8000
```

Open `http://localhost:8000/`.  T downloads `flyby.tif`; double-click toggles
fullscreen.  URL options: `?seed=N` or `?seed=time` (default 1, as shipped),
`?smoke=ribbon|solid|wire|trail`, `?timescale=X`.

`web/` is a static site; no JS build step or binding generator is involved.

### Native (macOS / Linux / Windows)

```sh
cargo run --release -- [--size 1280x720] [--seed N|time] [--smoke solid] [--timescale 2] [--tiff NAME]
```

T writes `flyby000.tif`, `flyby001.tif`, … (or `--tiff NAME`); Esc or X
quits.  Linux needs the usual
X11 / Wayland development packages for `minifb` (`libx11-dev libxkbcommon-dev
libwayland-dev` on Debian/Ubuntu).

Headless capture of a deterministic frame (fixed clock step):

```sh
cargo run --release -- --seed 1 --frames 400 --dump frame.ppm [--step-ms 16] [--keys F:VK,...]
```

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
* The app's additions (T render, smoke style, time scale) reuse those
  verified code paths on the screensaver.
* **`FLYBY2GL.exe`**: polygons match OpenGL exactly; OpenGL leaves line
  rasterization partly to the implementation, and lines differ from Apple's
  software renderer in a few dozen pixels per frame (≈0.02%).

See [`docs/PARITY.md`](docs/PARITY.md) for every adaptation and the details
that cannot be verified from source alone.

## Repository layout

```
src/            the port (library + native binary + wasm entry points)
web/            static browser host
assets/         data extracted from FLYBY2 (+ original licence)
tests/          asset loading and golden-frame tests
tools/          extraction script and the C reference harness
docs/PARITY.md  parity notes and known deviations
```

## Licence

The original FLYBY2 sources and data are Copyright 2022 Soji Yamakawa and
distributed under the BSD 3-Clause licence reproduced in
[`assets/LICENSE-FLYBY2`](assets/LICENSE-FLYBY2).  This port is offered under
the same terms.
