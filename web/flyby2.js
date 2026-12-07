// Browser host for the FLYBY2 engine: the screensaver inside the engine
// shell (main menu, options, developer console, FPS / performance /
// telemetry HUD).
//
// The wasm module (src/web.rs, built into web/pkg by scripts/build-web.sh)
// owns all simulation, rendering and UI.  It renders through the GPU back
// end (WebGPU, else WebGL2); when neither is available it falls back to the
// software renderer copied into a 2D canvas.  This file sizes the canvas to
// the window in device pixels, forwards keyboard / mouse input and stores
// the settings in localStorage.
//
// URL parameters:  ?seed=N       rand() seed (default 1: the shipped x64 UCRT
//                                 build keeps rand() state per thread, so the
//                                 worker thread always starts from 1)
//                   ?seed=time    srand((long)time(NULL)) as the source reads
//                   ?smoke=S      ribbon (default), solid, wire or trail
//                   ?timescale=X  speed-up factor (>= 1)
//                   ?menu=0       start flying without the main menu
//                   ?enhanced=1   2x supersampling, 32-bit colour, hi-res clock
//                   ?renderer=R   gpu (default when available) or software
//                   ?gpu=0        do not use the GPU at all (2D canvas)
//                   ?gpu=webgl    use WebGL2 even where WebGPU is available
//                   ?exec=CMDS    console commands to run at start
//                   ?config=0     ignore (and do not save) stored settings

import init, { WebApp, create_gpu } from "./pkg/flyby2.js";

const params = new URLSearchParams(location.search);
const CONFIG_KEY = "flyby2.config";

function showError(msg) {
  const el = document.getElementById("err");
  el.textContent = msg;
  el.style.display = "grid";
}

// The canvas is sized in device pixels (devicePixelRatio), so the 3D view
// and the UI render at the display's native resolution on high-DPI screens.
function dpr() {
  return Math.max(1, Math.min(4, window.devicePixelRatio || 1));
}

function screenSize() {
  const r = dpr();
  return [Math.max(1, Math.floor(window.innerWidth * r)), Math.max(1, Math.floor(window.innerHeight * r))];
}

function storage(fn) {
  try {
    return fn(window.localStorage);
  } catch (_) {
    return null;
  }
}

async function main() {
  const wasm = await init();
  const seedParam = params.get("seed");
  const seed =
    seedParam === null ? 1 : seedParam === "time" ? Math.floor(Date.now() / 1000) >>> 0 : Number(seedParam) >>> 0;
  const useConfig = params.get("config") !== "0";

  let canvas = document.getElementById("screen");
  let [w, h] = screenSize();
  canvas.width = w;
  canvas.height = h;
  const app = new WebApp(w, h, seed, params.get("menu") !== "0");
  app.set_pixel_ratio(dpr());

  // GPU back end; a canvas that got a GPU context cannot fall back to 2D,
  // so a failed attempt is replaced by a fresh canvas.
  let ctx = null;
  if (params.get("gpu") !== "0") {
    try {
      app.attach_gpu(await create_gpu(canvas, w, h, params.get("gpu") === "webgl"));
    } catch (e) {
      console.warn("FLYBY2: no GPU back end, using the software renderer:", e);
      const fresh = canvas.cloneNode(false);
      canvas.replaceWith(fresh);
      canvas = fresh;
    }
  }
  if (!app.backend()) ctx = canvas.getContext("2d", { alpha: false });
  canvas.dataset.backend = app.backend() || "canvas2d";
  console.info("FLYBY2 renderer:", canvas.dataset.backend);

  if (useConfig) {
    const saved = storage((s) => s.getItem(CONFIG_KEY));
    if (saved) app.exec(saved, true);
  }
  const smoke = params.get("smoke");
  if (["ribbon", "solid", "wire", "trail"].includes(smoke)) app.exec("smoke_style " + smoke, true);
  const timeScale = Number(params.get("timescale"));
  if (timeScale > 0) app.set_timescale(timeScale);
  if (params.get("enhanced") === "1") app.exec("enhanced 1", true);
  const renderer = params.get("renderer");
  if (renderer === "gpu" || renderer === "software") app.exec("r_renderer " + renderer, true);
  if (params.get("exec")) app.exec(params.get("exec"), true);

  // Keys: KeyboardEvent.keyCode is the Windows virtual-key code.  Browser
  // shortcuts that would fight the engine (Tab focus, Backspace, quick
  // find, F5 reload) are suppressed; modifier combinations pass through.
  const swallow = new Set([8, 9, 32, 37, 38, 39, 40, 116, 191, 222, 192]);
  window.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    app.key(e.keyCode);
    if (e.key && e.key.length === 1) app.text(e.key);
    if (swallow.has(e.keyCode)) e.preventDefault();
  });

  function pointer(e) {
    const r = canvas.getBoundingClientRect();
    app.pointer(((e.clientX - r.left) * canvas.width) / r.width, ((e.clientY - r.top) * canvas.height) / r.height);
  }
  canvas.addEventListener("pointermove", pointer);
  canvas.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    pointer(e);
    canvas.setPointerCapture?.(e.pointerId);
    app.button(true);
  });
  canvas.addEventListener("pointerup", (e) => {
    if (e.button !== 0) return;
    pointer(e);
    app.button(false);
  });
  canvas.addEventListener(
    "wheel",
    (e) => {
      const lines = e.deltaMode === 1 ? e.deltaY : e.deltaY / 40;
      app.wheel(Math.max(-6, Math.min(6, lines)));
      e.preventDefault();
    },
    { passive: false }
  );
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());
  canvas.addEventListener("dblclick", () => {
    if (app.wants_cursor()) return;
    if (document.fullscreenElement) document.exitFullscreen();
    else canvas.requestFullscreen?.();
  });

  function downloadTiff() {
    const bytes = app.take_tiff();
    if (!bytes) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([bytes], { type: "image/tiff" }));
    a.download = "flyby.tif";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 10000);
  }

  function saveConfig() {
    const text = app.take_config();
    if (text && useConfig) storage((s) => s.setItem(CONFIG_KEY, text));
  }

  let cursor = "";
  let last = 0;
  function tick(now) {
    requestAnimationFrame(tick);
    const cap = app.fps_max();
    if (cap > 0 && now - last < 1000 / cap - 1) return;
    last = now;
    // Window size or devicePixelRatio (zoom, moving to another monitor).
    const [nw, nh] = screenSize();
    if (nw !== w || nh !== h) {
      [w, h] = [nw, nh];
      canvas.width = w;
      canvas.height = h;
      app.set_pixel_ratio(dpr());
      app.resize(w, h);
    }
    const onGpu = app.frame();
    downloadTiff();
    saveConfig();
    if (!onGpu) {
      const fw = app.width();
      const fh = app.height();
      const px = new Uint8ClampedArray(wasm.memory.buffer, app.rgba_ptr(), fw * fh * 4);
      ctx.putImageData(new ImageData(px, fw, fh), 0, 0);
    }
    const want = app.wants_cursor() ? "default" : "none";
    if (want !== cursor) {
      canvas.style.cursor = want;
      cursor = want;
    }
  }
  requestAnimationFrame(tick);
}

main().catch((e) => showError("FLYBY2 failed to start: " + e));
