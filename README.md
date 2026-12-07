# FLYBY2 — Rust port

A source-faithful Rust port of **FLYBY2**, the Windows airshow screensaver by
Soji Yamakawa (CaptainYS), built on his *Blue Impulse* 3D library and *Aurora*
helpers.  One code base runs in the browser (WebAssembly + canvas) and as a
native desktop app on macOS, Linux and Windows.

The goal is behaviour parity with the original C code, not a remake: the port
reproduces the original software renderer down to its polygon-fill DDA, its
16-bit colour quantisation, its depth-sort tree, the Microsoft C `rand()`
sequence and even its fixed scratch-memory budget.  Frames are checked
**pixel-for-pixel** against the original C sources compiled on the same machine
(see [Parity](#parity)).

## Running

### Web

```sh
./scripts/build-web.sh          # cargo build --target wasm32-unknown-unknown, copies web/flyby2.wasm
cd web && python3 -m http.server 8000
# open http://localhost:8000/           (?seed=N or ?seed=time; default 1, as shipped)
```

`web/` is a static site (`index.html`, `flyby2.js`, `flyby2.wasm`); no JS
build step or binding generator is involved.  Double-click toggles fullscreen.

### Native (macOS / Linux / Windows)

```sh
cargo run --release -- [--size 1280x720] [--seed N|time]
```

Any key closes the window, as a screensaver would.  Linux needs the usual X11 /
Wayland development packages for `minifb` (`libx11-dev libxkbcommon-dev
libwayland-dev` on Debian/Ubuntu).

Headless capture of a deterministic frame (fixed clock step):

```sh
cargo run --release -- --seed 1 --frames 400 --dump frame.ppm [--step-ms 16]
```

## What is ported

The port follows the screensaver build, `FLYBY2/flyby2_s/flyby2_s.c`, linked
against `impulse_win32scsv` (the software renderer), Aurora and Skyhawk — the
same configuration as the shipped `FLYBY2/binary/flyby2_s.scr` (an x64 MSVC
build; see `docs/PARITY.md`):

| Original | Port |
| --- | --- |
| `flyby2_s/flyby2_s.c` – show selection, maneuvers, `PassedTime`, `DrawScreen` | `src/flyby.rs` |
| `flyby2_s/data.c` – embedded airport + 25 models | `assets/screensaver/*.txt` (extracted verbatim) |
| `impulse/src/i3dg.c`, `i3dgobj.c`, `i3dgbbox.c` – insert/overwrite pipeline, z-sort tree, shading, ground/sky | `src/impulse/gfx.rs` |
| `impulse/src/winscsv/iwinscsv.c`, `iwildcat.c`, `iwcpolyg.c`, `impulse/src/iscrn.c` – 16-bpp DIB, region fill, lines, screen clipping | `src/impulse/raster.rs` |
| `impulse/src/icalc.c`, `icalctab.c`, `itwist.c` | `src/impulse/calc.rs`, `tables.rs` |
| `impulse/src/imodel.c` – SRF models | `src/impulse/srf.rs` |
| `impulse/src/i2dpict.c` – PC2 pictures (runway, signal boards) | `src/impulse/pc2.rs` |
| `impulse/src/iterrain.c` – terrain mesh | `src/impulse/terrain.rs` |
| `aurora/src/afldfile.c`, `ashare.c`, `impulse/src/ifield.c` – fields, packed objects | `src/impulse/field.rs` |
| `aurora/src/asmoke.c` – ribbon smoke and vapour trails | `src/aurora/smoke.rs` |
| `impulse/src/iutil.c`, `skyhawk/SRC/args.c` – text parsing | `src/impulse/text.rs` |
| MSVC CRT `rand()`/`srand()` | `src/rng.rs` |

Code the screensaver cannot reach (orthographic projection, solid/net smoke,
text, TIFF/EPS/VRML output, the OpenGL back ends) is not ported.

## Parity

`tools/ref/` builds the **original, unmodified C sources** from `FLYBY2/` into
a reference binary: a small fake `windows.h` stubs GDI onto a memory DIB so the
real `iwinscsv.c`/`iwildcat.c`/`iwcpolyg.c` code runs, `clock()` is made
deterministic, and `sin`/`cos`/`tan`/`atan` come from the same `libm` crate the
port uses.

```sh
tools/ref/build.sh                       # needs the original sources in ./FLYBY2
tools/ref/compare.sh SEED FRAMES [WxH] [STEP_MS]
tools/ref/golden.sh                      # regenerate tests/golden_frames.txt
cargo test --release                     # checks the golden frames (no FLYBY2 needed)
```

Current status: every comparison run so far is **identical** — 105 sweep cases
covering seeds, frame counts up to 4000 (several shows), sizes from 320×200 to
1921×1080 and clock steps from 1 ms to 50 ms, including frames where the
original runs out of scratch memory and drops primitives.  The wasm build
matches the same golden frames, and the golden test also passes on Linux.

See [`docs/PARITY.md`](docs/PARITY.md) for every adaptation and the details
that cannot be verified from source alone.

## Repository layout

```
src/            the port (library + native binary + wasm entry points)
web/            static browser host
assets/         data extracted from FLYBY2/flyby2_s/data.c (+ original licence)
tests/          asset loading and golden-frame tests
tools/          extraction script and the C reference harness
docs/PARITY.md  parity notes and known deviations
```

## Licence

The original FLYBY2 sources and data are Copyright 2022 Soji Yamakawa and
distributed under the BSD 3-Clause licence reproduced in
[`assets/LICENSE-FLYBY2`](assets/LICENSE-FLYBY2).  This port is offered under
the same terms.
