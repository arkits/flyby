// Browser host for the FLYBY2 screensaver port.
//
// The wasm module (built from src/web.rs) owns all simulation and rendering;
// this file only supplies the clock, sizes the canvas to the window in CSS
// pixels and copies each finished frame into it.
//
// URL parameters:  ?seed=N     rand() seed (default 1: the shipped x64 UCRT
//                               build keeps rand() state per thread, so the
//                               worker thread always starts from 1)
//                   ?seed=time  srand((long)time(NULL)) as the source reads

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
