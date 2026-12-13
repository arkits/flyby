// Browser host for the FLYBY2 engine: the screensaver inside the engine
// shell (main menu, options, developer console, FPS / performance /
// telemetry HUD).
//
// The wasm module (src/web.rs, built into web/pkg by scripts/build-web.sh)
// owns all simulation, rendering and UI; runtime.js runs its frame loop.
// Where the browser supports OffscreenCanvas the loop runs in a web worker
// (worker.js), so the page itself never blocks; otherwise, or if the worker
// cannot get a GPU, it runs here on the main thread.  Rendering uses WebGPU,
// else WebGL2, else the software renderer in a 2D canvas.  This file sizes
// the canvas to the window in device pixels, forwards keyboard / mouse
// input, downloads TIFF renders and stores the settings in localStorage.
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
//                   ?worker=0     run on the main thread (no web worker)
//                   ?threads=0    single-threaded build even when the page is
//                                 cross-origin isolated (scripts/serve-web.py)
//                   ?mode=M       show (default) or flight
//                   ?camera=C     tower, chase, cockpit, orbit, free, director
//                   ?exec=CMDS    console commands to run at start
//                   ?config=0     ignore (and do not save) stored settings
//                   ?bench=SECS   log frame-rate statistics after SECS seconds

import { start } from "./runtime.js";

const params = new URLSearchParams(location.search);
const CONFIG_KEY = "flyby2.config";
const useConfig = params.get("config") !== "0";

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

function freshCanvas() {
  const old = document.getElementById("screen");
  const fresh = old.cloneNode(false);
  old.replaceWith(fresh);
  return fresh;
}

let send = () => {};
let showCursor = true;
let canvas = document.getElementById("screen");

// Messages from the engine (runtime.js), wherever it runs.
// Sound: the engine computes a mix (see src/audio/mod.rs) and the page
// plays it through WebAudio, since a worker has no AudioContext.  Browsers
// only allow audio after a user gesture, so the graph starts on the first
// key or click.
// The engine sends finished band and tone parameters (Mix::to_array), so
// this graph mirrors the native synth (Synth in src/audio/mod.rs): per
// voice, one looping white-noise source cut into a low rumble, a resonant
// low-pass roar and a quiet 4-pole top band, plus whine and fan tones.
// Biquad low-pass Q is in dB here: Butterworth 0.707 = -3.01 dB.
const qdB = (q) => 20 * Math.log10(q);
const sound = {
  ctx: null,
  voices: [],
  start() {
    if (this.ctx) {
      if (this.ctx.state === "suspended") this.ctx.resume();
      return;
    }
    const AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) return;
    const ctx = (this.ctx = new AC());
    const noise = ctx.createBuffer(1, ctx.sampleRate * 4, ctx.sampleRate);
    const d = noise.getChannelData(0);
    for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1;
    this.master = ctx.createGain();
    this.master.gain.value = 0;
    const comp = ctx.createDynamicsCompressor();
    comp.threshold.value = -10;
    comp.knee.value = 12;
    comp.ratio.value = 4;
    this.master.connect(comp).connect(ctx.destination);
    const harmonics = ctx.createPeriodicWave(new Float32Array(3), new Float32Array([0, 1, 0.3]));
    const lowpass = (q) => {
      const f = ctx.createBiquadFilter();
      f.type = "lowpass";
      f.Q.value = qdB(q);
      return f;
    };
    const level = (to) => {
      const g = ctx.createGain();
      g.gain.value = 0;
      g.connect(to);
      return g;
    };
    for (let i = 0; i < 7; i++) {
      const gain = ctx.createGain();
      gain.gain.value = 0;
      const pan = ctx.createStereoPanner ? ctx.createStereoPanner() : ctx.createGain();
      gain.connect(pan).connect(this.master);
      const src = ctx.createBufferSource();
      src.buffer = noise;
      src.loop = true;
      const rumble = lowpass(0.707);
      const rumbleGain = level(gain);
      src.connect(rumble).connect(rumbleGain);
      const body = lowpass(1.2);
      const bodyGain = level(gain);
      src.connect(body).connect(bodyGain);
      const air1 = lowpass(0.541);
      const air2 = lowpass(1.307);
      const airGain = level(gain);
      src.connect(air1).connect(air2).connect(airGain);
      const whine = ctx.createOscillator();
      whine.setPeriodicWave(harmonics);
      const whineGain = level(gain);
      whine.connect(whineGain);
      const fan = ctx.createOscillator();
      fan.setPeriodicWave(harmonics);
      const fanGain = level(gain);
      fan.connect(fanGain);
      src.start(0, Math.random() * 4);
      whine.start();
      fan.start();
      this.voices.push({ gain, pan, rumble, rumbleGain, body, bodyGain, air1, air2, airGain, whine, whineGain, fan, fanGain });
    }
    // cockpit alarm (Alarm in src/audio/mod.rs): a buzzy odd-harmonic tone
    // whose pitch and level are scheduled a little ahead, cycle by cycle
    this.alarm = ctx.createOscillator();
    this.alarm.setPeriodicWave(ctx.createPeriodicWave(new Float32Array(6), new Float32Array([0, 1, 0, 1 / 3, 0, 1 / 5])));
    this.alarmGain = ctx.createGain();
    this.alarmGain.gain.value = 0;
    this.alarm.connect(this.alarmGain).connect(this.master);
    this.alarm.start();
    this.alarmKind = 0;
    this.alarmNext = 0;
    this.noise = noise;
    this.boomId = 0;
  },
  // A crash (boom_shape in src/audio/mod.rs): noise through a low-pass
  // sweeping from a crack down to a rumble, over a short low thump.
  boom(t) {
    const ctx = this.ctx;
    const src = ctx.createBufferSource();
    src.buffer = this.noise;
    const lp = ctx.createBiquadFilter();
    lp.type = "lowpass";
    lp.Q.value = qdB(0.9);
    lp.frequency.setValueAtTime(2710, t);
    lp.frequency.setTargetAtTime(110, t, 1 / 3);
    const g = ctx.createGain();
    const gain = 0.9 * 2.2;
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(gain * 1.15, t + 0.006);
    g.gain.setTargetAtTime(gain * 0.3, t + 0.006, 0.45);
    g.gain.setTargetAtTime(0, t + 1.2, 1.8);
    src.connect(lp).connect(g).connect(this.master);
    src.start(t, Math.random() * 3);
    src.stop(t + 5);
    const thump = ctx.createOscillator();
    thump.frequency.setValueAtTime(68, t);
    thump.frequency.setTargetAtTime(38, t, 0.125);
    const tg = ctx.createGain();
    tg.gain.setValueAtTime(0.9 * 0.8, t);
    tg.gain.setTargetAtTime(0, t, 0.35);
    thump.connect(tg).connect(this.master);
    thump.start(t);
    thump.stop(t + 3);
  },
  // Same shapes as Alarm::tone: 1 = pull up (0.35 s sweep 450 -> 1250 Hz
  // every 0.5 s), 2 = stall (0.09 s beeps at 1050 Hz every 0.16 s).
  alarmSet(kind, t) {
    const ALARM_GAIN = 0.22;
    const g = this.alarmGain.gain;
    const f = this.alarm.frequency;
    if (kind !== this.alarmKind) {
      this.alarmKind = kind;
      g.cancelScheduledValues(t);
      f.cancelScheduledValues(t);
      g.setValueAtTime(0, t);
      this.alarmNext = t + 0.01;
    }
    if (!kind) return;
    const [period, on] = kind === 1 ? [0.5, 0.35] : [0.16, 0.09];
    while (this.alarmNext < t + 0.25) {
      const s = this.alarmNext;
      if (kind === 1) {
        f.setValueAtTime(450, s);
        f.linearRampToValueAtTime(1250, s + on);
      } else {
        f.setValueAtTime(1050, s);
      }
      g.setValueAtTime(0, s);
      g.linearRampToValueAtTime(ALARM_GAIN, s + 0.01);
      g.setValueAtTime(ALARM_GAIN, s + on - 0.015);
      g.linearRampToValueAtTime(0, s + on);
      this.alarmNext = s + period;
    }
  },
  // v: [master, then 7 voices (wind first) of gain, pan, rumble Hz, rumble,
  //     roar Hz, roar, air Hz, air, whine Hz, whine, fan Hz, fan, then the
  //     alarm (0 none, 1 pull up, 2 stall) and the crash boom id]
  set(v) {
    if (!this.ctx || this.ctx.state !== "running") return;
    const t = this.ctx.currentTime;
    const k = 0.04;
    const nyq = this.ctx.sampleRate * 0.45;
    const hz = (p, x) => p.setTargetAtTime(Math.min(Math.max(x, 10), nyq), t, k);
    this.master.gain.setTargetAtTime(v[0], t, k);
    this.voices.forEach((s, i) => {
      const o = 1 + i * 12;
      const [gain, pan, rHz, r, bHz, b, aHz, a, wHz, w, fHz, f] = v.slice(o, o + 12);
      s.gain.gain.setTargetAtTime(gain, t, k);
      if (s.pan.pan) s.pan.pan.setTargetAtTime(pan, t, k);
      hz(s.rumble.frequency, rHz);
      s.rumbleGain.gain.setTargetAtTime(r, t, k);
      hz(s.body.frequency, bHz);
      s.bodyGain.gain.setTargetAtTime(b, t, k);
      hz(s.air1.frequency, aHz);
      hz(s.air2.frequency, aHz);
      s.airGain.gain.setTargetAtTime(a, t, k);
      if (wHz > 0) hz(s.whine.frequency, wHz);
      s.whineGain.gain.setTargetAtTime(w, t, k);
      if (fHz > 0) hz(s.fan.frequency, fHz);
      s.fanGain.gain.setTargetAtTime(f, t, k);
    });
    this.alarmSet(v[1 + 7 * 12] | 0, t);
    const boom = v[2 + 7 * 12] | 0;
    if (boom !== this.boomId) {
      this.boomId = boom;
      if (boom) this.boom(t);
    }
  },
};
for (const ev of ["keydown", "pointerdown", "touchstart"]) {
  window.addEventListener(ev, () => sound.start(), { passive: true });
}

function onEngine(m) {
  switch (m.type) {
    case "audio":
      sound.set(m.v);
      break;
    case "ready":
      canvas.dataset.backend = m.backend;
      console.info(
        "FLYBY2 renderer:",
        m.backend,
        worker ? "(worker)" : "(main thread)",
        m.threads > 1 ? `${m.threads} CPU threads` : `single-threaded${m.note ? " (" + m.note + ")" : ""}`
      );
      break;
    case "cursor":
      showCursor = m.show;
      canvas.style.cursor = m.show ? "default" : "none";
      break;
    case "config":
      if (useConfig) storage((s) => s.setItem(CONFIG_KEY, m.text));
      break;
    case "tiff": {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([m.bytes], { type: "image/tiff" }));
      a.download = "flyby.tif";
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 10000);
      break;
    }
    case "bench":
      console.info("FLYBY2 bench: " + JSON.stringify(m.report));
      document.title = "BENCH " + JSON.stringify(m.report);
      break;
    case "fallback":
      console.warn("FLYBY2: worker has no GPU, running on the main thread:", m.reason);
      worker?.terminate();
      worker = null;
      runMainThread(freshCanvas()).catch((e) => showError("FLYBY2 failed to start: " + e));
      break;
  }
}

// Input is wired once on window/document and goes to whichever canvas and
// engine are current.
const swallow = new Set([8, 9, 32, 37, 38, 39, 40, 116, 191, 222, 192]);
window.addEventListener("keydown", (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  send({ type: "key", vk: e.keyCode, text: e.key && e.key.length === 1 ? e.key : "" });
  if (swallow.has(e.keyCode)) e.preventDefault();
});
// Releases end held flight controls; so does leaving the page.
window.addEventListener("keyup", (e) => send({ type: "keyup", vk: e.keyCode }));
window.addEventListener("blur", () => send({ type: "blur" }));

// A glTF model (.glb, or .gltf with embedded buffers) dropped on the page
// replaces the aircraft flying now.
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", async (e) => {
  e.preventDefault();
  for (const f of e.dataTransfer?.files ?? []) {
    if (!/\.(glb|gltf)$/i.test(f.name)) continue;
    const bytes = await f.arrayBuffer();
    send({ type: "model", name: f.name, bytes }, [bytes]);
  }
});

// Gamepads (W3C "standard" mapping).  Only the page can read them, so it
// polls once per display frame and forwards changes to the engine.
const PAD_BITS = [
  [0, 1], // A
  [1, 2], // B
  [2, 4], // X
  [3, 8], // Y
  [4, 16], // LB
  [5, 32], // RB
  [8, 64], // Back
  [9, 128], // Start
];
let lastPad = "";
function pollPad() {
  const pads = navigator.getGamepads ? navigator.getGamepads() : [];
  const gp = Array.from(pads || []).find((p) => p && p.connected && p.mapping === "standard");
  let pad = null;
  if (gp) {
    let buttons = 0;
    for (const [i, bit] of PAD_BITS) if (gp.buttons[i]?.pressed) buttons |= bit;
    const ax = (i) => Math.round((gp.axes[i] || 0) * 100) / 100;
    const bt = (i) => Math.round((gp.buttons[i]?.value || 0) * 100) / 100;
    pad = { lx: ax(0), ly: ax(1), rx: ax(2), ry: ax(3), lt: bt(6), rt: bt(7), buttons };
  }
  const key = JSON.stringify(pad);
  if (key !== lastPad) {
    lastPad = key;
    send({ type: "pad", pad });
  }
}

function pointerMsg(e) {
  const r = canvas.getBoundingClientRect();
  const [w, h] = screenSize();
  return { type: "pointer", x: ((e.clientX - r.left) * w) / r.width, y: ((e.clientY - r.top) * h) / r.height };
}
document.addEventListener("pointermove", (e) => {
  if (e.target === canvas) send(pointerMsg(e));
});
document.addEventListener("pointerdown", (e) => {
  if (e.target !== canvas || e.button !== 0) return;
  send(pointerMsg(e));
  canvas.setPointerCapture?.(e.pointerId);
  send({ type: "button", down: true });
});
document.addEventListener("pointerup", (e) => {
  if (e.button !== 0) return;
  send(pointerMsg(e));
  send({ type: "button", down: false });
});
document.addEventListener(
  "wheel",
  (e) => {
    if (e.target !== canvas) return;
    const lines = e.deltaMode === 1 ? e.deltaY : e.deltaY / 40;
    send({ type: "wheel", lines: Math.max(-6, Math.min(6, lines)) });
    e.preventDefault();
  },
  { passive: false }
);
document.addEventListener("contextmenu", (e) => e.preventDefault());
document.addEventListener("dblclick", (e) => {
  if (e.target !== canvas || showCursor) return;
  if (document.fullscreenElement) document.exitFullscreen();
  else canvas.requestFullscreen?.();
});

// Window size or devicePixelRatio (zoom, moving to another monitor).
let [w, h] = screenSize();
function watchSize() {
  pollPad();
  const [nw, nh] = screenSize();
  if (nw !== w || nh !== h) {
    [w, h] = [nw, nh];
    send({ type: "resize", width: w, height: h, ratio: dpr() });
  }
  requestAnimationFrame(watchSize);
}

function initMessage() {
  return {
    width: w,
    height: h,
    ratio: dpr(),
    query: location.search,
    savedConfig: useConfig ? storage((s) => s.getItem(CONFIG_KEY)) : null,
  };
}

async function runMainThread(c) {
  canvas = c;
  const engine = await start({
    ...initMessage(),
    canvas,
    offscreen: false,
    post: onEngine,
    freshCanvas: () => (canvas = freshCanvas()),
  });
  send = (m) => engine.handle(m);
}

let worker = null;
function runWorker() {
  worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  worker.onmessage = (e) => onEngine(e.data);
  worker.onerror = (e) => {
    e.preventDefault?.();
    onEngine({ type: "fallback", reason: e.message || "worker error" });
  };
  const off = canvas.transferControlToOffscreen();
  worker.postMessage({ type: "init", ...initMessage(), canvas: off }, [off]);
  send = (m, transfer) => worker?.postMessage(m, transfer || []);
}

const workerOk = params.get("worker") !== "0" && typeof Worker !== "undefined" && "transferControlToOffscreen" in canvas;
requestAnimationFrame(watchSize);
if (workerOk) runWorker();
else runMainThread(canvas).catch((e) => showError("FLYBY2 failed to start: " + e));
