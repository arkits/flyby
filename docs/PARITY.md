# Parity notes

This file records exactly what the port reproduces, how it was checked, and
where it has to adapt or choose.  "Original" means the C sources in `FLYBY2/`.

## Which program is ported

`FLYBY2/` contains two front ends:

* `flyby2/FLYBY.C` — the standalone window app (reads `FLYBY.INF`, `PassedTime`
  busy-waits for at least 0.02 s, smoke from `flyby2/ASMOKE.C`).
* `flyby2_s/flyby2_s.c` — **the Windows screensaver**, which this port follows.

Differences that follow from that choice, all taken from `flyby2_s`:

* Data comes from `LoadEmbeddedFile()`: the field and 25 models embedded in
  `data.c`.  The model list includes the **hangar** (so it can fly the show)
  and omits the tower.
* Smoke is `ARS_RIBBONSMOKE`, altitude 120.
* `PassedTime()` has no 0.02 s minimum; the simulation advances by the real
  time between frames.
* Smoke code is Aurora's `asmoke.c` (anti-trembling ribbon walk, `rt<tc`
  colour test), not `flyby2/ASMOKE.C`.
* Keyboard input never reaches the program: in the screensaver build
  `BiUpdateDevice` runs on the worker thread, which owns no window, so the
  "PRESS X-KEY TO EXIT" help text and the TIFF capture key are unreachable.

## What the shipped binary tells us

`FLYBY2/binary/flyby2_s.scr` is the screensaver as distributed.  Its headers
and strings establish:

* it is `flyby2_s.c` with the embedded data (`PCK signal.pc2 48`, ...),
  linked against the **software DIB back end** (imports `CreateDIBSection`,
  no `OPENGL32.dll`);
* it is a **PE32+ x86-64** build linked against the **Universal CRT**
  (`VCRUNTIME140.dll`, `api-ms-win-crt-*.dll`).

Consequences the port follows:

* **Struct layout.**  x64 MSVC has 64-bit pointers and 32-bit `long`, which is
  exactly the layout of the `tools/ref` harness (clang, 64-bit, `long`
  forced to 32 bits).  The port's default scratch-memory layout,
  `Layout::MSVC_X64`, is therefore verified end to end.  The hand-derived
  32-bit layout is still available (`--layout x86`).
* **Floating point.**  x64 code uses SSE2 doubles (no x87 extended
  precision), like the port.  Only the transcendental functions differ:
  UCRT `sin`/`cos`/`tan`/`atan` versus the `libm` crate.
* **Random sequence.**  `srand((long)time(NULL))` runs in `ScSvInitialize`
  on the GUI thread, but every `rand()` runs in `FlyByMain` on the worker
  thread started with `CreateThread`.  The UCRT keeps the `rand()` state per
  thread, starting at 1, so the shipped screensaver plays **the same sequence
  on every launch** — the clock seed never reaches it.  The port defaults to
  seed 1 accordingly; `?seed=time` / `--seed time` gives what the source text
  appears to intend, and `?seed=N` / `--seed N` picks any sequence.

## Verified against the original

`tools/ref` compiles the original sources unmodified and captures the DIB at
`BiSwapBuffers`.  The Rust port reproduces those frames bit-for-bit (see
README for the sweep).  This covers, among others:

* the screensaver back end: `(W+1)×(H+1)` DIB (`GetWindowRect` + 1), 16 bpp
  X1R5G5B5 (`WcGetColorIndex16`), `WcLine` Bresenham, the WildCat region fill
  (`WcDDA` crossing tables, 14 crossings per scanline, vertex peak handling)
  and `BiClipPolygScrn`/`BiClipLineScrn`;
* the insert/overwrite pipeline: overwrite pass (ground/sky, runway PC2s, blue
  grid) followed by the z-sorted pass (hangars, tower, terrain, signal boards,
  aircraft, smoke), including the tree insertion order for equal depths, the
  per-model polygon sort (`BiDrwSrfAttach`) and near-plane clipping;
* `BIANGLEF` float storage, `BiQuickNormalize`'s table lookups, `BiPow60` and
  the shading integer arithmetic;
* the MSVC `rand()` sequence, and with it the original quirk that
  `rand()%0x10000` only yields headings 0..32767 (half the compass);
* the scratch-memory budget: the three 128 KiB `BiWork` buffers are emulated
  by counters, so when a frame has too much smoke the original drops
  primitives and so does the port (with the x64 layout above).

## Adaptations and choices

| Topic | Original | Port | Why |
| --- | --- | --- | --- |
| Math library | UCRT `sin`/`cos`/`tan`/`atan` (x64, SSE2) | `libm` crate (musl algorithms) on every target | The UCRT implementations are not available outside Windows; one pure library makes web and all native builds bit-identical, and the reference harness links the same functions. Results can differ from the shipped binary in the last ulp, which can move an edge by one pixel. |
| Scratch layout | x64 MSVC struct sizes | `Layout::MSVC_X64` (object core 64 B, polygon 72, line 56, model 104) | Matches the shipped build and the reference harness. |
| Display depth | `GetDeviceCaps(BITSPIXEL)`; ≥16 bpp gives a 16-bit DIB, 8 bpp a palette | always the 16-bit path | Every modern display is ≥16 bpp. |
| 5→8 bit expansion | done by GDI when blitting | `v << 3` | GDI's 555→888 conversion, assumed. |
| Window | full screen, buffer capped at 4096 | browser: canvas sized to the window in CSS pixels; native: resizable window (default 640×480) | The buffer keeps the original `(W+1)×(H+1)` sizing and is rebuilt on resize (the original never resizes). |
| Frame pacing | unthrottled loop on a worker thread | `requestAnimationFrame` on the web; unthrottled natively | See "Frame-rate dependence" below. |
| `clock()` | milliseconds since start (`CLOCKS_PER_SEC` 1000) | `performance.now()` / `Instant`, floored to ms | |
| Random seed | effectively 1 (see above) | 1; `seed=time` or `seed=N` overrides | |
| Exit | any key / mouse activity ends the screensaver | native: any key closes; web: input ignored, double-click toggles fullscreen | |

### Frame-rate dependence

The original draws one frame per simulation step and never sleeps, so how a
show looks depends on how fast the machine renders:

* a smoke node is appended every frame and the ribbon instance holds at most
  1000 nodes (dropping 100 at a time when full), so the visible trail covers
  about 1000 frames — all 30 s of smoke life at 30 fps, roughly 16 s at
  60 fps, only a few seconds at several hundred fps;
* turn rates use `(long)(t*8192.0F)` per frame, so truncation slows pitching
  and turning by up to a few percent at very high frame rates, and with
  `clock()`'s 1 ms resolution frames faster than 1 ms advance nothing;
* very long trails can exhaust the scratch memory, dropping the newest smoke
  polygons.

The port reproduces all of these exactly *for a given sequence of frame
times* (that is what the comparisons check).  In a browser the frame rate is
the display's refresh rate, so trails look like the original at 60 Hz (or
120 Hz) rather than like the unthrottled screensaver on a modern PC, which
renders far faster than any display.

## Not ported (unreachable from the screensaver)

Orthographic projection, solid and net smoke, `BiInsRoundPolyg`, text
primitives and the help string, TIFF/EPS/VRML/ray-trace output, `FLD` files
nested in fields, loading data from external files, and the OpenGL screensaver
variant (`flyby2_s_gl.scr`, `impulse_win32scsvogl`).
