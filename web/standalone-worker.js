// Runs the standalone FLYBY2.exe port: one DrawScreen + PassedTime per
// animation frame.  PassedTime busy-waits in wasm exactly like the original.

const t0 = performance.now();
let wasm = null;
let canvas = null;
let ctx = null;
let pendingSize = null;
const keys = [];

function post(type, extra) {
  postMessage({ type, ...extra });
}

function flushMessages() {
  const ptr = wasm.flyby_message();
  const len = wasm.flyby_message_len();
  if (len > 0) {
    const text = new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, ptr, len));
    post("message", { text });
  }
}

const nextFrame = self.requestAnimationFrame ? (f) => self.requestAnimationFrame(f) : (f) => setTimeout(f, 0);

function tick() {
  if (pendingSize) {
    const { width, height } = pendingSize;
    pendingSize = null;
    wasm.flyby_resize(width, height);
  }
  while (keys.length) wasm.flyby_key(keys.shift());
  const ptr = wasm.flyby_frame();
  flushMessages();
  const tiffPtr = wasm.flyby_tiff();
  const tiffLen = wasm.flyby_tiff_len();
  if (tiffLen > 0) {
    const bytes = new Uint8Array(wasm.memory.buffer, tiffPtr, tiffLen).slice();
    postMessage({ type: "tiff", name: "flyby.tif", bytes }, [bytes.buffer]);
  }
  if (wasm.flyby_exited()) {
    post("exited");
    return;
  }
  const w = wasm.flyby_width();
  const h = wasm.flyby_height();
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  ctx.putImageData(new ImageData(new Uint8ClampedArray(wasm.memory.buffer, ptr, w * h * 4), w, h), 0, 0);
  nextFrame(tick);
}

async function init(m) {
  canvas = m.canvas;
  ctx = canvas.getContext("2d", { alpha: false });
  const imports = { env: { flyby_now_ms: () => performance.now() - t0 } };
  const url = new URL("flyby2.wasm", import.meta.url);
  let instance;
  try {
    instance = (await WebAssembly.instantiateStreaming(fetch(url), imports)).instance;
  } catch (_) {
    instance = (await WebAssembly.instantiate(await (await fetch(url)).arrayBuffer(), imports)).instance;
  }
  wasm = instance.exports;
  const init = m.opengl ? wasm.flyby_init_standalone_gl : wasm.flyby_init_standalone;
  init(Math.max(1, m.width), Math.max(1, m.height), m.seed, m.timeScale);
  flushMessages();
  if (wasm.flyby_exited()) {
    post("exited");
    return;
  }
  nextFrame(tick);
}

onmessage = (e) => {
  const m = e.data;
  if (m.type === "init") init(m).catch((err) => post("error", { text: String(err) }));
  else if (m.type === "key") keys.push(m.vk);
  else if (m.type === "resize") pendingSize = { width: Math.max(1, m.width), height: Math.max(1, m.height) };
};
