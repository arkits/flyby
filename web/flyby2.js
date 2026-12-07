// Browser host for the FLYBY2 engine: the screensaver inside the engine
// shell (main menu, options, developer console, FPS / performance /
// telemetry HUD).
//
// The wasm module (built from src/web.rs) owns all simulation, rendering
// and UI; this file only supplies the clock, sizes the canvas to the window
// in CSS pixels, forwards keyboard / mouse input, stores the settings in
// localStorage and copies each finished frame into the canvas.
//
// URL parameters:  ?seed=N       rand() seed (default 1: the shipped x64 UCRT
//                                 build keeps rand() state per thread, so the
//                                 worker thread always starts from 1)
//                   ?seed=time    srand((long)time(NULL)) as the source reads
//                   ?smoke=S      ribbon (default), solid, wire or trail
//                   ?timescale=X  speed-up factor (>= 1)
//                   ?menu=0       start flying without the main menu
//                   ?enhanced=1   2x supersampling, 32-bit colour, hi-res clock
//                   ?exec=CMDS    console commands to run at start
//                   ?config=0     ignore (and do not save) stored settings

const canvas = document.getElementById("screen");
const ctx = canvas.getContext("2d", { alpha: false });
const params = new URLSearchParams(location.search);
const t0 = performance.now();
const CONFIG_KEY = "flyby2.config";

function showError(msg) {
  const el = document.getElementById("err");
  el.textContent = msg;
  el.style.display = "grid";
}

async function load() {
  const imports = { env: { flyby_now_ms: () => performance.now() - t0 } };
  const url = new URL("flyby2.wasm", import.meta.url);
  try {
    return (await WebAssembly.instantiateStreaming(fetch(url), imports)).instance;
  } catch (_) {
    const bytes = await (await fetch(url)).arrayBuffer();
    return (await WebAssembly.instantiate(bytes, imports)).instance;
  }
}

// The canvas is sized in device pixels (devicePixelRatio), so both the 3D
// view and the UI are rendered at the display's native resolution on
// high-DPI screens; `mat_resolution_scale` trades that for speed.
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
  const wasm = (await load()).exports;
  const seedParam = params.get("seed");
  const seed =
    seedParam === null ? 1 : seedParam === "time" ? Math.floor(Date.now() / 1000) >>> 0 : Number(seedParam) >>> 0;
  const useConfig = params.get("config") !== "0";

  let [w, h] = screenSize();
  wasm.flyby_init(w, h, seed, params.get("menu") === "0" ? 0 : 1);

  const encoder = new TextEncoder();
  function exec(text, quiet) {
    const bytes = encoder.encode(text);
    const ptr = wasm.flyby_alloc(bytes.length);
    new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
    wasm.flyby_exec(bytes.length, quiet ? 1 : 0);
  }

  if (useConfig) {
    const saved = storage((s) => s.getItem(CONFIG_KEY));
    if (saved) exec(saved, true);
  }
  const smoke = { ribbon: 1, wire: 2, trail: 4, solid: 8 }[params.get("smoke")];
  if (smoke) wasm.flyby_set_smoke(smoke);
  const timeScale = Number(params.get("timescale"));
  if (timeScale > 0) wasm.flyby_set_timescale(timeScale);
  if (params.get("enhanced") === "1") exec("enhanced 1", true);
  if (params.get("exec")) exec(params.get("exec"), true);

  // Keys: KeyboardEvent.keyCode is the Windows virtual-key code.  Browser
  // shortcuts that would fight the engine (Tab focus, Backspace, quick
  // find, F5 reload) are suppressed; modifier combinations pass through.
  const swallow = new Set([8, 9, 32, 37, 38, 39, 40, 116, 191, 222, 192]);
  window.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    wasm.flyby_key(e.keyCode);
    if (e.key && e.key.length === 1) wasm.flyby_char(e.key.codePointAt(0));
    if (swallow.has(e.keyCode)) e.preventDefault();
  });

  function pointer(e) {
    const r = canvas.getBoundingClientRect();
    const sx = canvas.width / r.width;
    const sy = canvas.height / r.height;
    wasm.flyby_pointer((e.clientX - r.left) * sx, (e.clientY - r.top) * sy);
  }
  canvas.addEventListener("pointermove", pointer);
  canvas.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    pointer(e);
    canvas.setPointerCapture?.(e.pointerId);
    wasm.flyby_button(1);
  });
  canvas.addEventListener("pointerup", (e) => {
    if (e.button !== 0) return;
    pointer(e);
    wasm.flyby_button(0);
  });
  canvas.addEventListener(
    "wheel",
    (e) => {
      const lines = e.deltaMode === 1 ? e.deltaY : e.deltaY / 40;
      wasm.flyby_wheel(Math.max(-6, Math.min(6, lines)));
      e.preventDefault();
    },
    { passive: false }
  );
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());

  function downloadTiff() {
    const ptr = wasm.flyby_tiff();
    const n = wasm.flyby_tiff_len();
    if (n <= 0) return;
    const bytes = new Uint8Array(wasm.memory.buffer, ptr, n).slice();
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([bytes], { type: "image/tiff" }));
    a.download = "flyby.tif";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 10000);
  }

  const decoder = new TextDecoder();
  function saveConfig() {
    const ptr = wasm.flyby_config();
    const n = wasm.flyby_config_len();
    if (n <= 0 || !useConfig) return;
    const text = decoder.decode(new Uint8Array(wasm.memory.buffer, ptr, n));
    storage((s) => s.setItem(CONFIG_KEY, text));
  }

  canvas.addEventListener("dblclick", () => {
    if (wasm.flyby_wants_cursor()) return;
    if (document.fullscreenElement) document.exitFullscreen();
    else canvas.requestFullscreen?.();
  });

  let cursor = "";
  let last = 0;
  function tick(now) {
    requestAnimationFrame(tick);
    const cap = wasm.flyby_fps_max();
    if (cap > 0 && now - last < 1000 / cap - 1) return;
    last = now;
    // Window size or devicePixelRatio (zoom, moving to another monitor).
    const [nw, nh] = screenSize();
    if (nw !== w || nh !== h) {
      [w, h] = [nw, nh];
      wasm.flyby_resize(w, h);
    }
    const ptr = wasm.flyby_frame();
    downloadTiff();
    saveConfig();
    const fw = wasm.flyby_width();
    const fh = wasm.flyby_height();
    if (canvas.width !== fw || canvas.height !== fh) {
      canvas.width = fw;
      canvas.height = fh;
    }
    const px = new Uint8ClampedArray(wasm.memory.buffer, ptr, fw * fh * 4);
    ctx.putImageData(new ImageData(px, fw, fh), 0, 0);
    const want = wasm.flyby_wants_cursor() ? "default" : "none";
    if (want !== cursor) {
      canvas.style.cursor = want;
      cursor = want;
    }
  }
  requestAnimationFrame(tick);
}

main().catch((e) => showError("FLYBY2 failed to start: " + e));
