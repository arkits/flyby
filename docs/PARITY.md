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
  primitives and so does the port.  Verified with the LP64 struct layout of the
  reference build (`--layout lp64`).

## Adaptations and choices

| Topic | Original | Port | Why |
| --- | --- | --- | --- |
| Math library | MSVC CRT `sin`/`cos`/`tan`/`atan` (x87 on Win32) | `libm` crate (musl algorithms) on every target | MSVC/x87 results cannot be reproduced exactly; one pure library makes web and all native builds bit-identical, and the reference harness links the same functions. Results can differ from a real Win32 run in the last ulp, which can move an edge by one pixel. |
| Scratch layout | 32-bit MSVC struct sizes | `Layout::WIN32` (hand-derived: object core 48 B, polygon 64, line 56, model 104) | Only matters when a frame exhausts the budget. The LP64 layout exists to compare with the 64-bit reference build. |
| Display depth | `GetDeviceCaps(BITSPIXEL)`; ≥16 bpp gives a 16-bit DIB, 8 bpp a palette | always the 16-bit path | Every modern display is ≥16 bpp. |
| 5→8 bit expansion | done by GDI when blitting | `v << 3` | GDI's 555→888 conversion, assumed. |
| Window | full screen, buffer capped at 4096 | browser: canvas sized to the window in CSS pixels; native: resizable window (default 640×480) | The buffer keeps the original `(W+1)×(H+1)` sizing and is rebuilt on resize (the original never resizes). |
| Frame pacing | unthrottled loop on a worker thread | `requestAnimationFrame` on the web; unthrottled natively | `clock()` is read at the same points, so motion depends only on elapsed time. |
| `clock()` | milliseconds since start (`CLOCKS_PER_SEC` 1000) | `performance.now()` / `Instant`, floored to ms | |
| Random seed | `srand((long)time(NULL))` | Unix time in seconds; `?seed=N` / `--seed N` overrides | See note below. |
| Exit | any key / mouse activity ends the screensaver | native: any key closes; web: input ignored, double-click toggles fullscreen | |

### Note on the random seed

`srand()` is called in `ScSvInitialize` on the GUI thread, but every `rand()`
call happens in `FlyByMain` on the worker thread created by `CreateThread`.
With a multithreaded Microsoft CRT the `rand()` state is per thread and starts
at 1, so such a build would show the same sequence on every launch.  Whether
the shipped `.scr` behaved that way depends on the CRT it was linked with,
which the sources do not say.  The port follows the source text (seed from
the clock); `?seed=1` / `--seed 1` gives the per-thread-CRT behaviour.

## Not ported (unreachable from the screensaver)

Orthographic projection, solid and net smoke, `BiInsRoundPolyg`, text
primitives and the help string, TIFF/EPS/VRML/ray-trace output, `FLD` files
nested in fields, loading data from external files, and the OpenGL screensaver
variant (`flyby2_s_gl.scr`, `impulse_win32scsvogl`).
