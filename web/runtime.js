// The FLYBY2 engine loop, shared by the page (main-thread mode) and the
// web worker (OffscreenCanvas mode).  It owns the wasm WebApp: GPU set-up,
// settings from the URL and the saved config, the frame loop, and the
// software fallback into a 2D context.  It talks to the page only through
// `post(message, transfer)` and `handle(message)`, so the same code runs on
// either side of a postMessage boundary.
//
// Messages to the page: {type: "ready", backend}, {type: "cursor", show},
// {type: "tiff", bytes}, {type: "config", text}, {type: "fallback", reason}.
// Messages from the page: {type: "key", vk, text}, {type: "pointer", x, y},
// {type: "button", down}, {type: "wheel", lines},
// {type: "resize", width, height, ratio}.

import init, { WebApp, create_gpu, create_gpu_offscreen } from "./pkg/flyby2.js";

export async function start({ canvas, width, height, ratio, query, savedConfig, offscreen, post, freshCanvas }) {
  const params = new URLSearchParams(query);
  const wasm = await init();
  const seedParam = params.get("seed");
  const seed =
    seedParam === null ? 1 : seedParam === "time" ? Math.floor(Date.now() / 1000) >>> 0 : Number(seedParam) >>> 0;

  let w = width;
  let h = height;
  canvas.width = w;
  canvas.height = h;
  const app = new WebApp(w, h, seed, params.get("menu") !== "0");
  app.set_pixel_ratio(ratio);

  // GPU back end.  A canvas that got a GPU context cannot fall back to 2D:
  // on the page it is replaced by a fresh one; in a worker the page is told
  // to restart on the main thread.
  if (params.get("gpu") !== "0") {
    const webglOnly = params.get("gpu") === "webgl";
    try {
      app.attach_gpu(await (offscreen ? create_gpu_offscreen : create_gpu)(canvas, w, h, webglOnly));
    } catch (e) {
      if (offscreen) {
        post({ type: "fallback", reason: String(e) });
        return null;
      }
      console.warn("FLYBY2: no GPU back end, using the software renderer:", e);
      canvas = freshCanvas();
      canvas.width = w;
      canvas.height = h;
    }
  }
  const ctx = app.backend() ? null : canvas.getContext("2d", { alpha: false });
  post({ type: "ready", backend: app.backend() || "canvas2d" });

  if (savedConfig) app.exec(savedConfig, true);
  const smoke = params.get("smoke");
  if (["ribbon", "solid", "wire", "trail"].includes(smoke)) app.exec("smoke_style " + smoke, true);
  const timeScale = Number(params.get("timescale"));
  if (timeScale > 0) app.set_timescale(timeScale);
  if (params.get("enhanced") === "1") app.exec("enhanced 1", true);
  const renderer = params.get("renderer");
  if (renderer === "gpu" || renderer === "software") app.exec("r_renderer " + renderer, true);
  if (params.get("exec")) app.exec(params.get("exec"), true);

  let cursor = null;
  let last = 0;
  const raf = self.requestAnimationFrame ? (f) => self.requestAnimationFrame(f) : (f) => setTimeout(() => f(performance.now()), 16);
  function tick(now) {
    raf(tick);
    const cap = app.fps_max();
    if (cap > 0 && now - last < 1000 / cap - 1) return;
    last = now;
    const onGpu = app.frame();
    const tiff = app.take_tiff();
    if (tiff) post({ type: "tiff", bytes: tiff.buffer }, [tiff.buffer]);
    const cfg = app.take_config();
    if (cfg) post({ type: "config", text: cfg });
    if (!onGpu) {
      const fw = app.width();
      const fh = app.height();
      const px = new Uint8ClampedArray(wasm.memory.buffer, app.rgba_ptr(), fw * fh * 4);
      ctx.putImageData(new ImageData(px, fw, fh), 0, 0);
    }
    const want = app.wants_cursor();
    if (want !== cursor) {
      cursor = want;
      post({ type: "cursor", show: want });
    }
  }
  raf(tick);

  return {
    canvas,
    handle(m) {
      switch (m.type) {
        case "key":
          app.key(m.vk);
          if (m.text) app.text(m.text);
          break;
        case "pointer":
          app.pointer(m.x, m.y);
          break;
        case "button":
          app.button(m.down);
          break;
        case "wheel":
          app.wheel(m.lines);
          break;
        case "resize":
          if (m.width !== w || m.height !== h) {
            w = m.width;
            h = m.height;
            canvas.width = w;
            canvas.height = h;
          }
          app.set_pixel_ratio(m.ratio);
          app.resize(w, h);
          break;
      }
    },
  };
}
