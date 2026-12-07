// Browser host for the FLYBY2 port: the screensaver plus the standalone
// app's extras (T renders the scene to flyby.tif, smoke styles, time scale).
//
// The wasm module (built from src/web.rs) owns all simulation and rendering;
// this file only supplies the clock, sizes the canvas to the window in CSS
// pixels, forwards the T key and copies each finished frame into the canvas.
//
// URL parameters:  ?seed=N       rand() seed (default 1: the shipped x64 UCRT
//                                 build keeps rand() state per thread, so the
//                                 worker thread always starts from 1)
//                   ?seed=time    srand((long)time(NULL)) as the source reads
//                   ?smoke=S      ribbon (default), solid, wire or trail
//                   ?timescale=X  speed-up factor (>= 1)

const canvas = document.getElementById("screen");
const ctx = canvas.getContext("2d", { alpha: false });
const params = new URLSearchParams(location.search);
const t0 = performance.now();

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

function screenSize() {
  return [Math.max(1, Math.floor(window.innerWidth)), Math.max(1, Math.floor(window.innerHeight))];
}

async function main() {
  const wasm = (await load()).exports;
  const seedParam = params.get("seed");
  const seed =
    seedParam === null ? 1 : seedParam === "time" ? Math.floor(Date.now() / 1000) >>> 0 : Number(seedParam) >>> 0;

  let [w, h] = screenSize();
  wasm.flyby_init(w, h, seed);
  const smoke = { ribbon: 1, wire: 2, trail: 4, solid: 8 }[params.get("smoke")];
  if (smoke) wasm.flyby_set_smoke(smoke);
  const timeScale = Number(params.get("timescale"));
  if (timeScale > 0) wasm.flyby_set_timescale(timeScale);

  // T: KeyboardEvent.keyCode is the Windows virtual-key code.
  window.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    wasm.flyby_key(e.keyCode);
  });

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

  let pending = false;
  window.addEventListener("resize", () => { pending = true; });
  canvas.addEventListener("dblclick", () => {
    if (document.fullscreenElement) document.exitFullscreen();
    else canvas.requestFullscreen?.();
  });

  function tick() {
    if (pending) {
      pending = false;
      [w, h] = screenSize();
      wasm.flyby_resize(w, h);
    }
    const ptr = wasm.flyby_frame();
    downloadTiff();
    const fw = wasm.flyby_width();
    const fh = wasm.flyby_height();
    if (canvas.width !== fw || canvas.height !== fh) {
      canvas.width = fw;
      canvas.height = fh;
    }
    const px = new Uint8ClampedArray(wasm.memory.buffer, ptr, fw * fh * 4);
    ctx.putImageData(new ImageData(px, fw, fh), 0, 0);
    requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
}

main().catch((e) => showError("FLYBY2 failed to start: " + e));
