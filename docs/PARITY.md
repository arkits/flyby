# Parity notes

This file records exactly what the port reproduces, how it was checked, and
where it has to adapt or choose.  "Original" means the C sources in `FLYBY2/`.

## The app

What users run (web `/`, native default) is the screensaver inside the
engine shell (`src/engine`, `src/ui`).  The shell is a deliberate addition
and is kept outside the ported code:

* It draws the main menu, options dialog, console and HUD overlays on the
  *presented copy* of the frame.  `Raster::fb` is untouched, so `--dump` and
  the golden tests still see the original renderer's output.  With default
  settings the presented copy is `Raster::fb` verbatim.
* Options map onto things the port already has: the `FLYBY.INF` smoke
  styles (`smoke_style`) and the T key's TIFF render.  The app always draws
  with the screensaver's 2D back end; the DIB and OpenGL back ends are only
  used by the standalone programs (`--app standalone|standalone-gl`).
  Display-side options (render scale, upscale filter, brightness, contrast,
  colour grading, vignette, scanlines) act only on the presented copy.
* The GPU renderer (`r_renderer gpu`, the default when a GPU is available)
  is a new renderer, not a port: `src/gpu/scene.rs` builds world-space
  triangles from the same data (SRF models, terrain, PC2 pictures, smoke
  nodes) and poses (the port's `conv_l2g`/`rot_g2l`), and the camera
  reproduces `DrawScreen`'s projection exactly (a unit test checks a point
  lands on the same pixel).  Everything else differs by design: depth buffer
  instead of the depth-sort tree, MSAA, smooth shading on `R` vertices, a
  directional light with specular instead of the point light at eye + 1000,
  fog and sky gradient, translucent smoke (ribbons along `left`, solid smoke
  as camera-facing bands), a ground shadow, a noise-textured ground, and
  bloom in the post pass (`mat_bloom`), and camera-lens effects: a
  bokeh depth of field that autofocuses on the aircraft with a lag
  (`mat_dof`, `mat_dof_aperture`, `mat_dof_speed`; depth comes from a
  separate non-multisampled pass) and lateral chromatic aberration
  (`mat_chromatic`).  The bokeh is gathered at half resolution (bounded by
  per-tile maximum blur, upsampled depth-aware so in-focus edges stay
  sharp) and the bloom at quarter resolution, to hold 120 fps at Retina
  resolutions.  With `mat_tonemap` (default on) the scene is lit in
  linear HDR and mapped with an ACES curve applied to luminance, blending to
  per-channel in the highlights (`mat_exposure`); off keeps the LDR model.
  Runway markings, buildings and terrain get procedural surface detail
  (asphalt grain and worn paint, concrete with panel seams, the ground's
  noise).  These are GPU-only; the software renderer has no
  depth buffer to drive them.
  The scene is taken at `DrawScreen` time (the pose before `Proceed`), and
  the software rasteriser is skipped (`FlyBy::draw_raster`) except for the
  T key's TIFF render.  `r_renderer software` (or no GPU) presents the
  original renderer's frame, which is what `--dump`, the golden tests and
  `compare.sh` check.
* Enhanced options, all off by default, change what the port renders and are
  therefore deliberate deviations:
  * `mat_supersample` renders into a surface 2–4× the render size (capped
    at 24 Mpixel) and box-filters it down.  The projection scales with the
    surface, so the scene is the same, but 1-pixel lines become thinner.
  * `mat_truecolor` makes `Raster` store 8-bit channels (as the OpenGL back
    end does) instead of the 16-bit DIB's 5:5:5 (`Raster::truecolor`).
  * `host_hires_clock` lets the screensaver's `PassedTime` use the clock's
    fractional milliseconds (`FlyBy::hires_clock`) instead of `clock()`'s
    whole ones, so frame-to-frame steps are no longer quantised to 1 ms.
* `DrawFlags` (`r_drawsky`, `r_drawfield`, `r_drawgrid`, `r_drawaircraft`,
  `r_drawsmoke`, `r_drawvapor`) skip calls in `DrawScreen`; all on (the
  default) is the original sequence.
* Time: `PassedTime` reads a simulation clock that is the host clock scaled by
  `host_timescale` and frozen while paused; at 1× and unpaused it equals the
  host clock exactly.  The standalone app's time-scale argument
  (`--timescale`, `?timescale`) is still applied inside `PassedTime`.
  `nextshow` ends the current maneuver early (`FlyBy::skip_show`), and
  `newflight` restarts with a new `rand()` seed.
* Screensaver mode (`--screensaver`, Windows `/s`) restores the original's
  behaviour of running fullscreen and ending on any key, click or mouse
  movement (the original also ended on mouse movement; the port waits
  0.8 s and needs 24 px of travel so fullscreen transitions don't end it).
  It adds one independent show per monitor.  `/p` (preview in the control
  panel) is not supported and exits.
* In the browser the engine runs in a web worker on an `OffscreenCanvas`
  when available (`web/runtime.js` is the same loop on either side; the page
  forwards input and handles downloads and `localStorage`).  This only moves
  where the frame loop runs.
* CPU image stages that work row by row (supersample downsampling, scaling,
  post-processing) run on a rayon pool natively and in the browser's
  threaded build (`web/pkg-mt`, cross-origin-isolated pages only).  Rows are
  independent, so output is identical to the single-threaded build (checked
  natively and in Chrome); the ported rasteriser stays single-threaded.
* The wasm build enables SIMD (`simd128`); auto-vectorisation does not
  reassociate floating point, and the software frames were checked
  byte-identical to the native build.
* The engine combines the original solo routines and simulator formations
  in `sim_mode show`. It changes acts every 45 simulation seconds or on N.
  Legacy `classic` and `airshow` values choose the opening act. The port's
  original loop and raw reference path remain separate from this scheduling.
  Free flight and team displays use the 120 Hz simulator and draw through
  `FlyBy::draw_external` on software.
* The air show keeps playing behind the main menu and the options (from
  start-up); while that menu is unchanged its overlay is kept and only the
  scene is redrawn.  In free flight the menu stops the simulation clock,
  independently of manual pause, and retains the background. The engine uses
  Barlow Condensed and League Gothic for controls and headings, Share Tech
  Mono for readings and a subset of Shippori Mincho for Japanese labels.
  Orange panel outlines and mint numbers are drawn on the UI overlay.
  Warnings retain a readable white label while red stripes pulse.
* Both modes use `r_drawgrid` (off by default, legacy alias `sim_grid`)
  and the same GPU material, lighting and lens settings. They share
  dynamic sun and moon lighting, aerial haze, cloud shadows, procedural asphalt,
  and the aerial photographs of the real terrain (with mown grass blended in
  around the airfield). The photographs are separate files, not embedded:
  the web page fetches them after start-up and the native build reads them
  from `assets/terrain/`; until then, or without them, each layer is its
  photograph's mean colour. A third, sharper photograph (1.25 m/px) covers
  the 5 km around the field. Within about 2 km the photograph's shading
  also tilts the ground's lighting, giving it some relief. Forests in
  the photographs grow 3D trees (camera-facing conifer and broadleaf
  cards, `gpu/trees.rs`, `r_drawtrees`) within 2.6 km of the camera
  and below 3.5 km altitude. The terrain mesh's finest cell is 50 m.
  Every aircraft but the hangar uses a detailed model (`assets/models/`,
  `r_detailmodels`), fitted to the original's bounding box, except when
  it is under about 30 pixels long; the software renderer keeps the
  originals.  A model is imported when its aircraft first flies.  Its
  emissive (glTF) nozzle throats become `BRI` faces, so engine flames sit
  in them as they do in the originals' bright nozzles.  On the original
  models the GPU renderer lifts markings that lie coplanar on another
  face slightly off it (no z-fighting) and keeps the glazing test for
  blue faces of canopy size near the nose, so blue livery (F-86, Blue
  Angels) stays paint.  Vivid aircraft paint is muted toward real finishes (cool
  colours more than warm display-team colours) and carries panel seams, uneven plate tints,
  grime streaks and exhaust soot, laid out in each model's own frame
  (`Vertex::local`). The GPU rounds short
  smooth edges on aircraft within 150 m. Tone mapping adds sky reflections
  and treats saturated blue panels as glazing. Live simulator views use
  less lens blur than photo mode.
* The GPU renderer adds engine flames (a faint core at military power;
  a long afterburner plume with shock diamonds above 85% engine output)
  and navigation lights (red and green wing tips, a white tail light,
  double-flash white strobes and a red beacon) to every aircraft, found
  from each model's shape (`gpu/glow.rs`, `r_drawglow`): a nozzle is a
  bright rear-facing face group in the model's rear 40%, else a ring of
  the rear body below the fin.  They are small
  by day and glow at dusk and night.  The air show's solo routines,
  which have no engine model, show a steady flame.
* Swift and Meridian are simulator-only meshes with T4BLUE and T400
  flight parameters respectively. They use the existing ground-contact
  state to show wheels. The software draw temporarily borrows the matching
  aircraft slot and restores it afterward. Swift is the simulator's default
  aircraft (team displays and free flight); solo displays keep the original
  show and its models, and random selection the whole roster.  Both jets are
  lofted through Catmull-Rom-smoothed sections and carry unlit navigation
  lights and strobes. The simulator runway start now uses the main
  runway centreline at x = 92.81 m near the south threshold.
* The GPU simulator keeps both runway pictures and replaces the field's
  placeholder buildings with a detailed airport. Buildings and
  lights are scenery only. Grass, asphalt and concrete use embedded
  photographic textures with mipmaps. Cloud density is sampled through a
  2,400–3,340 m layer up to 31 km from the camera, including views looking
  down through the layer. Options → World controls the GPU sky, cloud
  density, fog and rain. Day length and weather use scaled simulation time.
  Atmospheric effects do not change physics or the software reference.
* Flight controls use a radial gamepad dead zone with a progressive stick
  response. Keyboard axes and gamepad rudder buttons ease into a turn and
  return to neutral faster on release. Simulator audio layers a low fan tone
  with the turbine and adjusts the noise spectrum with engine spool in both
  the native synthesiser and WebAudio.
* Cameras during solo displays: `cam_mode tower` (the default) is the
  original's eye, untouched.  The engine's cameras (chase, orbit, director)
  move on simulation time, so a paused show holds its shot; looking and
  zooming still use wall time.  Other cameras set `FlyBy::eye_override`
  (and `fov_tan`, `hide_aircraft` for the cockpit); `DrawScreen` still
  computes the original eye first, so the simulation and `rand()` sequence
  are the same whichever camera is used.
* Imported glTF models (`mdl_load`, dropped files on the web page)
  replace a built-in aircraft's `Srf` in every mode, Classic included, but
  only on that explicit request and only for the session; with none
  loaded the models are the original assets.
* Sound (`snd_enable`, default on) is an addition (the original is silent);
  it reads poses and never feeds back.  The screensaver mode opens no
  audio device.
* GPU-only additions with defaults on: a procedural cloud layer
  (`r_clouds`) and camera motion blur (`mat_motionblur`, reprojected from
  the depth code; nearer than the autofocus distance stays sharp),
  cascaded sun shadow maps (`r_shadows`; the flattened ground shadow
  remains beyond their 3 km reach and when they are off) and the real
  relief of Jackson Hole beyond 5 km from the field (`sim_terrain`, drawn with less fog:
  `fog_dist` 20000 instead of 12000).  Like the other GPU effects they do
  not touch the software frame.  The mountains are also solid in the
  engine's air show and free flight, but only while the GPU renderer
  draws them; Classic mode's simulation never sees them.
* Keys go to the shell's bindings, not to the screensaver (which ignores
  them); T is bound to the original T-key path.  Esc opens the menu rather
  than quitting.  The standalone app's help text, X-key exit, 0.02 s frame
  cap and 640×480 window are not part of the app.

## The programs

`FLYBY2/` contains two front ends, built into three shipped binaries
(`FLYBY2/binary`), all ported:

* `flyby2_s/flyby2_s.c` — **the screensaver** `flyby2_s.scr`.
* `flyby2/FLYBY.C` — **the standalone window app**, built twice: `FLYBY2.exe`
  on the software DIB back end (`impulse_win32`) and `FLYBY2GL.exe` on the
  OpenGL back end (`impulse_win32ogl`).

### The screensaver

Differences from the app, all taken from `flyby2_s`:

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

### The standalone app

* Data comes from files: `FLYBY.INF` (`FIELD`, `AIRCRAFT`, `ALTITUDE`, smoke
  type) and the `.FLD`/`.SRF`/`.PC2`/`.TER` files next to the executable,
  loaded with Impulse's own loaders (`ifield.c`, no packed objects).  The port
  ships the `FLYBY2/binary` copies (22 aircraft, ribbon smoke) and resolves
  names case-insensitively as Windows does; native `--data DIR` overlays a
  directory.
* `PassedTime()` busy-waits until at least 0.02 s have passed (the shipped
  exes contain the `0.02` constant; the screensaver does not), and the first
  argument is a time scale (`max(1, atof(av[1]))`).
* Smoke is `flyby2/ASMOKE.C`: every smoke kind walks back from the newest node,
  and the colour test is `tc<rt`.  With the default `tc=0` that evaluates
  `(int)(0*rt/0)` = `(int)NaN`, which on x64 is `0x80000000` and is added to
  every smoke colour component; for shaded ribbons this makes segments whose
  integer diffuse term is odd come out white.  All four smoke types (solid,
  wire, trail, ribbon) are ported; solid smoke uses `BiInsRoundPolyg`.
* Keys reach the program: `WM_KEYDOWN` goes through the original virtual-key
  table into a key buffer read one key per frame by `BiInkey`.  X sets
  `QuitFlag` (the frame finishes, then the program ends); T opens the "TIFF
  FILE NAME" dialog and renders the frame to a TIFF; any other mapped key shows
  "PRESS X-KEY TO EXIT" for 30 frames.  Unmapped keys (e.g. Alt) do nothing.
* The DIB back end (`win32dib`) differs from the screensaver's: the DIB is the
  client area (no `+1`), `BiDrawPolyg2D` first plots vertex 0 with `WcPset`,
  `BiDrawRect2D` orders its corners, and text is drawn with `TextOut`.
* `srand((long)time(NULL))` and `rand()` run on the same thread, so the app
  really is clock-seeded; the port does the same (`?seed=N`/`--seed N`
  override).

### The OpenGL app

The shipped `FLYBY2GL.exe` imports only 2D OpenGL calls (`glOrtho`,
`glVertex2i`, the GLU tessellator, bitmap font lists) — no `glVertex3*` or
`glNormal*`.  It was built by the CMake build, which, unlike the old
makefiles, does not define `BIACCEL3D`: the software 3D pipeline (painter's
algorithm, shading, smoke) runs exactly as in `FLYBY2.exe`, and only
`BiDrawPolyg2D`/`BiDrawLine2D`/text go through OpenGL (`iopengl.c`), in true
colour, without the WildCat rasteriser, its screen clipping or its
scratch-memory pushes.

## What the shipped binaries tell us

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

`FLYBY2.exe` and `FLYBY2GL.exe` are likewise PE32+ x86-64 UCRT builds, so
the same layout and floating-point notes apply to them.

## Verified against the original

`tools/ref` compiles the original sources unmodified, as x86-64 code (run
under Rosetta on Apple silicon) so that conversions such as `(int)NaN` behave
as in the shipped x64 builds, and captures the DIB at `BiSwapBuffers`.  The
Rust port reproduces those frames — and the standalone app's TIFF files —
bit-for-bit (see README for the sweeps).  This covers, among others:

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
  primitives and so does the port (with the x64 layout above);
* the standalone app: `LoadFile`, the file loaders, `PassedTime`'s busy-wait,
  the time scale, `BiInkey`, X/T keys (including their `PassedTime` resets),
  window resizes, all smoke types and the `ASMOKE.C` colour quirk;
* the TIFF renderer (`irender.c` and friends): per-pixel lighting, the
  Gouraud-weighted round triangles of models and solid smoke, line depth,
  the triangulator, the window→640×480 scaling and the TIFF file layout.

The OpenGL app is compared against the original `iopengl.c` drawing through
macOS's software OpenGL renderer (`tools/ref/compare_gl.sh`).  Polygon
coverage matches exactly (pixel-centre sampling, fan vs. tessellated
odd-winding coverage chosen by `BiQuickCheckConvexS`).  Lines differ in a few
dozen pixels per frame (≈0.02%; long, almost horizontal lines change row at
slightly different points): OpenGL leaves line rasterization partly to the
implementation, so no single answer exists — Windows drivers differ among
themselves the same way.

## Adaptations and choices

| Topic | Original | Port | Why |
| --- | --- | --- | --- |
| Math library | UCRT `sin`/`cos`/`tan`/`atan` (x64, SSE2) | `libm` crate (musl algorithms) on every target | The UCRT implementations are not available outside Windows; one pure library makes web and all native builds bit-identical, and the reference harness links the same functions. Results can differ from the shipped binary in the last ulp, which can move an edge by one pixel. |
| Scratch layout | x64 MSVC struct sizes | `Layout::MSVC_X64` (object core 64 B, polygon 72, line 56, model 104) | Matches the shipped build and the reference harness. |
| Display depth | `GetDeviceCaps(BITSPIXEL)`; ≥16 bpp gives a 16-bit DIB, 8 bpp a palette | always the 16-bit path | Every modern display is ≥16 bpp. |
| 5→8 bit expansion | done by GDI when blitting | `v << 3` | GDI's 555→888 conversion, assumed. |
| Window | full screen, buffer capped at 4096 | browser: canvas sized to the window in device pixels (`devicePixelRatio`); native: resizable window (default 640×480) | The buffer keeps the original `(W+1)×(H+1)` sizing and is rebuilt on resize (the original never resizes). |
| Frame pacing | unthrottled loop on a worker thread | `requestAnimationFrame` on the web; unthrottled natively | See "Frame-rate dependence" below. |
| `clock()` | milliseconds since start (`CLOCKS_PER_SEC` 1000) | `performance.now()` / `Instant`, floored to ms | |
| Random seed | effectively 1 (see above) | 1; `seed=time` or `seed=N` overrides | |
| Exit | any key / mouse activity ends the screensaver | the engine shell takes keys and the mouse (menu, console, bindings); native quits from the menu; web double-click toggles fullscreen | |
| App help text | `TextOut`/`wglUseFontBitmaps` with `SYSTEM_FIXED_FONT` (Fixedsys) | hand-drawn Fixedsys-style 8-pixel glyphs on the same baseline | The Windows font bitmaps are not available; the reference harness stubs text out, so these pixels are not compared. |
| App TIFF dialog | `HtSaveFileDialog` (common file dialog) | web: downloads `flyby.tif`; native: `--tiff NAME` or `flybyNNN.tif` | No native file dialog in either host. |
| App window | 640×480 resizable window; closing asks "Really Quit?" | web: a resizable 640×480 box; native: resizable window, closes without asking | |
| App busy-wait | spins in `PassedTime` | spins too (natively; on the web inside a Worker) | Faithful timing; the page stays responsive. |
| GL pixel format | `ChoosePixelFormat` for 16 bits, which true-colour displays answer with 24/32 bits | 8 bits per channel | |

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

## Not ported

* Code none of the programs reaches: orthographic projection, net smoke,
  EPS/VRML output, BMP/PPM render output, the `BIACCEL3D` hardware-3D paths,
  and the OpenGL screensaver variant (`flyby2_s_gl.scr`), which was not
  shipped.
* Windows-only extras of the app's window: the "Really Quit?" confirmation and
  the system-menu colour-depth choice ("256 Colors" switches the DIB to an
  8-bit halftone palette whose first 40 entries come from Windows'
  `CreateHalftonePalette`, which cannot be reproduced exactly).
