# FLYBY2 — Rust port

A source-faithful Rust port of **FLYBY2**, the Windows airshow programs by
Soji Yamakawa (CaptainYS), built on his *Blue Impulse* 3D library and *Aurora*
helpers.  One code base runs in the browser (WebAssembly + canvas) and as a
native desktop app on macOS, Linux and Windows.

The engine combines the original screensaver routines and AI formations
in one **Air Show**. In **Free Flight** you take the controls. Both modes
share cameras, photo mode, sound and graphics settings.

* two renderers: a **GPU renderer** (`wgpu`: WebGPU or WebGL2 in the
  browser, Metal / Vulkan / DX12 natively) with a depth buffer, 4× MSAA,
  smooth shading on the models' rounded vertices, specular highlights, a
  sky gradient with sun glow, a procedural cloud layer, distance fog, a
  real terrain (USGS elevation and aerial photographs of Jackson Hole,
  Wyoming, meshed with distance-based detail and sampled anisotropically), translucent fading smoke, cascaded sun shadow
  maps (aircraft and buildings shade themselves and the ground), bloom, HDR lighting with
  filmic (ACES) tone mapping and exposure, procedural asphalt / worn paint
  on the runway and concrete on the buildings, and camera-lens effects
  (autofocus bokeh depth of field, camera motion blur that keeps the
  tracked aircraft sharp, chromatic aberration); and the **original
  software renderer**, ported bit-for-bit, which stays the parity
  reference and the fallback (`r_renderer software`, `?renderer=software`,
  R key);

* a **pause menu** over a cached view of the flight (Esc), an **options dialog** with
  Video / Effects / Simulation / HUD / Keyboard / World tabs, and a **developer
  console** (`` ` ``) with completion and history;
* a short **main menu**: Air Show, Free Flight and Options.  The graphics
  preset is the first row of Options › Video.  `gfx_preset original` (F7 toggles) is the
  shipped look: software renderer, 16-bit colour, millisecond clock, no
  post effects; `gfx_preset improved` is the GPU renderer with its effects
  (shadows, clouds, bloom, depth of field, motion blur), or 2×
  supersampling and 32-bit colour where there is no GPU;
* every option is a **console variable** (`cl_showfps 1`, `smoke_style wire`,
  `host_timescale 2`, …), keys are **bindable** (`bind K "toggle
  r_drawsmoke"`), and settings persist as a config file of commands;
* **enhanced mode** (`enhanced`, F6, `--enhanced`, `?enhanced=1`): 2×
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
  simulation + 3D, post-processing and UI), a heading ribbon, speed and altitude tapes, a pitch ladder and key
  hints.  The FPS counter, performance graph, key legend and the air
  show's hotkey card can be dragged anywhere with the mouse; the hotkey
  card comes up when the air show starts and whenever the mouse moves,
  and fades after three seconds.

With the GPU renderer every aircraft gets a weathered skin (muted paint,
panel seams, grime and exhaust soot), engine flames (afterburner
plumes with shock diamonds at full power) and blinking navigation lights
and strobes that stand out at dusk and night (`r_drawglow`).  Every
aircraft is drawn with a detailed model (intakes, canopies, nozzles with
glowing throats, wing-tip missiles; `r_detailmodels`, `assets/models/`),
built in Blender: the F-16, F/A-18 and Su-27 by
[`tools/models/jets.py`](tools/models/jets.py) with real paint schemes,
the other 21 by [`tools/models/fleet.py`](tools/models/fleet.py) wearing
the original's livery, transferred face by face from its `.SRF`.  A model
is imported when its aircraft first flies, and is swapped for the original
when the aircraft is only a few dozen pixels long.  The software renderer
keeps the original models.

The original software renderer remains available. The engine draws overlays
on a separate copy of the frame.

### Weather and local time

Open **Options → World** to choose dynamic weather, clear skies, scattered
clouds, overcast, rain or fog. A full day takes 24 simulation minutes by
default. Set Minutes per day to Hold to stop the sun while weather changes.
Try `env_time 18; env_day_minutes 0; env_weather scattered` for sunset.
The GPU renderer simulates lighting, visibility, clouds and rain. The
weather is visual and does not affect flight dynamics. The menu holds
both clocks and preserves any manual pause. The cloud slider scales coverage
in all modes.

### Default keys

| Key | Action | Key | Action |
| --- | --- | --- | --- |
| Esc | main menu | `` ` `` | developer console |
| F3 | Air Show / Free Flight | V | camera |
| O | photo mode | P | pause |
| N | next display or respawn | F5 | new flight |
| ↑ ↓ ← → or W S A D | stick (pitch, roll) | Q / E | rudder |
| Shift / Z (PgUp / PgDn) | throttle | B | brakes / airbrake |
| Space | smoke on/off (your aircraft) | R | GPU / software renderer |
| T | render TIFF | F6 | enhanced mode |
| F | FPS counter | G | performance graph |
| H | telemetry HUD | C / 1–4 | smoke style |
| K | smoke on/off (drawing) | J | vapour trails |
| − / = / Backspace | slower / faster / normal speed | M | colour grading |
| L | scanlines | U | sound on/off |
| F7 | graphics: original / improved | | |

All of these are rebindable on Options › Keyboard or with `bind`.  The standalone programs (`FLYBY2.exe` and its OpenGL build
`FLYBY2GL.exe`) are ported in full as well and verified against the
original, but are only exposed for validation (`--app standalone|standalone-gl`).

The goal is behaviour parity with the original C code, not a remake: the port
reproduces the original software renderer down to its polygon-fill DDA, its
16-bit colour quantisation, its depth-sort tree, the Microsoft C `rand()`
sequence and even its fixed scratch-memory budget.  Frames — and the TIFF files
the standalone app renders — are checked **bit-for-bit** against the original C
sources compiled on the same machine (see [Parity](#parity)).

## Game modes

`sim_mode` (F3, the main menu, Options › Simulation, `?mode=` on the web)
picks what flies:

* **show** (default) alternates between the original solo routines and
  AI formation displays every 45 simulation seconds. N skips to the next
  display (shown in the top-right corner with the GPU renderer). Choose the team size with `sim_formation`. Old `classic` and
  `airshow` commands start the same mode with solo or team flying first.
* **flight** — you fly the selected aircraft (`sim_aircraft`: Swift unless
  you pick another, or random).  Arrow keys or WASD are the stick, Q/E the rudder,
  Shift/Z the throttle, B the brakes, Space the smoke.  A key legend stays
  in the top-right corner.  **Flight assist** (`sim_assist`, on by default,
  Options › Simulation) builds held keys up over about half a second and
  levels the wings from gentle banks when you let go.  `runway` starts on
  the runway and N respawns after a crash.  A gamepad works too: left stick
  = stick, triggers = throttle down/up, bumpers = rudder, right stick =
  look, A = smoke, B = brakes, Y = camera, X = respawn (next display in
  the air show), Back = photo mode, Start = menu.

Choose **Swift** (a compact display jet) or **Meridian** (a longer-span
cabin jet) from the simulator aircraft menu. To see the airport from the
runway, enter `sim_mode flight; sim_aircraft Swift; runway` in the console.
For an exterior view try `sim_mode flight; sim_aircraft Meridian; cam_mode orbit`.
Both jets use the simulator's trainer flight model.

With the GPU renderer, the airport has a terminal, boarding bridges,
hangars, taxiways, runway lights and a control tower. The renderer uses
[embedded surface photography](assets/materials/README.md) and traces
light through a moving cloud layer. Set `r_clouds 0` for clear skies or
to save GPU time. The software renderer keeps the original airport.

The simulator (`src/sim/`) steps at a fixed 120 Hz, independent of the frame
rate.  Its flight model has lift with stall, induced and wave drag, thrust
lapse with altitude, engine spool lag and a fly-by-wire pitch law (stick
centred holds 1 g; full aft pulls to the g limit or the stall), with an
airframe table covering every model in the hangar.  The world is a real
place: the field sits on the floor of Jackson Hole, Wyoming, with the Teton
Range to the west and north (USGS 3DEP elevation and NAIP orthophotos,
public domain; see [`assets/terrain/README.md`](assets/terrain/README.md)).
The ground is flat within 5 km of the field and follows the real relief from
8.5 km (`sim_terrain`, `src/sim/terrain.rs`):
flying into a slope is a crash, and the HUD calls PULL UP when the flight
path meets one within eight seconds.  They exist where they are drawn, so
only with the GPU renderer; the air shows stay over the flat ground.
Forests in the photographs grow 3D trees near the camera (`r_drawtrees`).
`sim_goto X ALT Z [HDG]` puts your aircraft anywhere (metres east, up and
north of the field).
`runway` puts you on the runway threshold for a take-off.  The AI pilots fly
manoeuvres written in a small text format, `assets/maneuvers.txt`:

```
maneuver "Half Cuban"
  entry 170 300     // speed m/s, altitude m
  smoke on
  pull 225 4.5      // pull through 225 degrees at 4.5 g
  roll 180          // half roll
  pull 45 3
  smoke off
  level 2
end
```

Steps: `entry`, `level S`, `line S`, `pull DEG [G]`, `push DEG [G]`, `roll
DEG [RATE]`, `barrel DEG`, `turn DEG [BANK]`, `climb DEG`, `speed M/S`, `alt
M`, `throttle X`, `smoke on|off` (see `src/sim/pilot.rs`).  On the desktop
`sim_loadmaneuvers FILE` adds your own; `sim_maneuvers` lists them and
`sim_maneuver NAME` flies one next.

**Cameras** (`cam_mode`, V, `?camera=`): tower (the original's view from
the crowd line, with telephoto zoom), chase, cockpit, orbit (drag or right
stick to look, wheel to zoom), free camera, and director, which cuts
between tower, chase, fly-by, wingman, orbit and ground shots.  `cam_fov`
overrides the field of view.  Pausing freezes the cameras too: the
director holds its shot and the orbit stops turning, while you can still
look around and zoom.

**Photo mode** (O) pauses the world and gives an orbit camera with
aperture, focus, exposure and field-of-view controls.

**Sound** (`snd_enable`, `snd_volume`): each aircraft's engine roar and
turbine whine, with Doppler shift, distance attenuation, air absorption,
jet directivity and stereo panning, plus wind noise at speed.  Natively it
plays through `cpal`; in the browser the page builds a WebAudio graph and
starts it on the first key press or click.

**Your own aircraft** (glTF 2.0): `mdl_load plane.glb [F16]` on the desktop,
or drop a `.glb` on the web page, and it flies in place of a built-in
aircraft (the one flying now unless named), in every mode and both
renderers.  It is converted to the port's SRF model format (base colours
and vertex colours, no textures), scaled onto the replaced model's
bounding box and kept until `mdl_reset F16` (or `all`); `mdl_list` lists
the models.  Up to 12,000 triangles; glTF's +Z is the nose, +Y up.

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
`?config=0` (ignore stored settings), `?enhanced=1` (enhanced mode),
`?mode=show|flight`, `?camera=tower|chase|cockpit|orbit|free|director`.  The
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
Any static server works without those headers, single-threaded.  `web/` is a static site; the only build steps are
`wasm-bindgen` and copying the terrain photographs (`assets/terrain/*.jpg`)
to `web/terrain/` and the detailed models (`assets/models/*.glb`, about
3.7 MB) to `web/models/`.  They are not in the wasm: the page fetches them once the
engine is running (about 12 MB, decoded by the browser), and the ground is
flat colour until they arrive.  The native build reads them from
`assets/terrain/` (beside the executable, two levels up from it, the working
directory, `$FLYBY_ASSETS`, or the source tree) and falls back to the same
flat colour without them.

### Native (macOS / Linux / Windows)

```sh
cargo run --release -- [--size 1280x720] [--seed N|time] [--smoke solid] [--timescale 2] [--tiff NAME]
                       [--exec "cl_showfps 1; mat_vignette 1"] [--no-menu] [--no-config] [--enhanced]
```

T writes `flyby000.tif`, `flyby001.tif`, … (or `--tiff NAME`); close the
window (or `quit` in the console) to exit.  Settings are saved to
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
src/flyby.rs, src/impulse/, src/aurora/   the port (Classic mode, parity reference)
src/engine/     engine shell: cvars, commands, binds, clock, game modes
                (game.rs), presentation, menus and HUD (shell/)
src/sim/        simulator: math, flight model, AI pilots, world, cameras
src/gpu/        wgpu renderer (shaders in src/gpu/shaders/*.wgsl;
                r_reload_shaders reloads them in a desktop build)
src/audio/      sound mix and the native synthesiser
src/ui/         software painter, glyph cache, VGUI-style widgets
src/main.rs, src/native/  native host (args, window and event loop, drivers)
src/web.rs      wasm host
web/            static browser host
assets/         data extracted from FLYBY2 (+ original licence), manoeuvres, UI font
tests/          asset loading, golden frames, GPU image tests (tests/gpu_ref)
tools/          extraction script and the C reference harness
docs/PARITY.md  parity notes and known deviations
```

## Licence

The original FLYBY2 sources and data are Copyright 2022 Soji Yamakawa and
distributed under the BSD 3-Clause licence reproduced in
[`assets/LICENSE-FLYBY2`](assets/LICENSE-FLYBY2).  This port is offered under
the same terms. The flight deck takes visual cues from the Original theme of
[Evangelion UI](https://www.ff.bio/ui/evangelion). Its controls are drawn
by the simulator's own Rust painter. The embedded faces are
[Barlow Condensed](assets/fonts/barlowcondensed/OFL.txt),
[League Gothic](assets/fonts/leaguegothic/OFL.txt),
[Share Tech Mono](assets/fonts/sharetechmono/OFL.txt) and a small Japanese
label subset of [Shippori Mincho](assets/fonts/shipporimincho/OFL.txt), under the
SIL Open Font License. The fallback face is a Latin subset of Wine's Tahoma replacement
(LGPL 2.1, [`assets/fonts/LICENSE-WineTahoma`](assets/fonts/LICENSE-WineTahoma)),
a metric-compatible stand-in for Microsoft Tahoma, which cannot be
redistributed.
