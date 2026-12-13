// The FLYBY2 engine loop, shared by the page (main-thread mode) and the
// web worker (OffscreenCanvas mode).  It owns the wasm WebApp: GPU set-up,
// settings from the URL and the saved config, the frame loop, and the
// software fallback into a 2D context.  It talks to the page only through
// `post(message, transfer)` and `handle(message)`, so the same code runs on
// either side of a postMessage boundary.
//
// Messages to the page: {type: "ready", backend}, {type: "cursor", show},
// {type: "tiff", bytes}, {type: "config", text}, {type: "fallback", reason},
// {type: "bench", report} (?bench=SECS: frame statistics after SECS seconds).
// Messages from the page: {type: "key", vk, text}, {type: "keyup", vk},
// {type: "blur"}, {type: "pad", pad}, {type: "pointer", x, y},
// {type: "button", down}, {type: "wheel", lines},
// {type: "resize", width, height, ratio}.

// The threaded build (web/pkg-mt: rayon on Web Workers for the CPU image
// stages) needs a cross-origin-isolated page for SharedArrayBuffer, and runs
// only in the worker: rayon blocks with Atomics.wait, which the page's main
// thread may not do.  Anything else uses the single-threaded web/pkg.
async function loadPackage(params, offscreen) {
  let note = "";
  const isolated = self.crossOriginIsolated && typeof SharedArrayBuffer !== "undefined";
  if (offscreen && isolated && params.get("threads") !== "0") {
    try {
      const pkg = await import("./pkg-mt/flyby2.js");
      const wasm = await pkg.default();
      const n = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 4) - 1));
      await pkg.initThreadPool(n);
      return { pkg, wasm, shared: true };
    } catch (e) {
      note = "threaded build failed: " + e;
    }
  } else {
    note = !offscreen ? "main thread" : !isolated ? "page not cross-origin isolated" : "threads=0";
  }
  const pkg = await import("./pkg/flyby2.js");
  return { pkg, wasm: await pkg.default(), shared: false, note };
}

// The terrain's aerial photographs (web/terrain/, copied from assets/terrain
// by the build) are not in the wasm: they are fetched once the engine runs,
// decoded by the browser and handed over as RGBA.  Until they arrive the
// ground is flat colour.
async function loadAerialPhotos(app) {
  try {
    // layers: near (±8 km), far (±40 km), close (±2.56 km)
    const files = ["jackson_near.jpg", "jackson_far.jpg", "jackson_close.jpg"].map((f) =>
      fetch(new URL("terrain/" + f, import.meta.url)).then((r) => {
        if (!r.ok) throw new Error(f + ": HTTP " + r.status);
        return r.blob();
      }),
    );
    for (let layer = 0; layer < files.length; layer++) {
      const bmp = await createImageBitmap(await files[layer], {
        colorSpaceConversion: "none",
        premultiplyAlpha: "none",
      });
      const side = bmp.width;
      const rows = bmp.height;
      const c = new OffscreenCanvas(side, rows);
      const g = c.getContext("2d", { willReadFrequently: true });
      g.drawImage(bmp, 0, 0);
      bmp.close();
      const px = g.getImageData(0, 0, side, rows).data;
      app.set_aerial_photo(layer, side, new Uint8Array(px.buffer, px.byteOffset, px.byteLength));
    }
  } catch (e) {
    console.warn("FLYBY2: no aerial photographs:", e);
  }
}

// The detailed aircraft (web/models/, from assets/models), fetched in
// parallel; each is imported only once it flies.
async function loadDetailModels(app) {
  const names = app.detail_models();
  const got = await Promise.all(
    names.map(async (name) => {
      try {
        const r = await fetch(new URL("models/" + name + ".glb", import.meta.url));
        if (!r.ok) throw new Error("HTTP " + r.status);
        return [name, new Uint8Array(await r.arrayBuffer())];
      } catch (e) {
        console.warn("FLYBY2: no detailed " + name + ":", e);
        return null;
      }
    }),
  );
  for (const g of got) if (g) app.add_detail_model(g[0], g[1]);
}

export async function start({ canvas, width, height, ratio, query, savedConfig, offscreen, post, freshCanvas }) {
  const params = new URLSearchParams(query);
  const { pkg, wasm, shared, note } = await loadPackage(params, offscreen);
  const { WebApp, create_gpu, create_gpu_offscreen } = pkg;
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
  post({ type: "ready", backend: app.backend() || "canvas2d", threads: pkg.thread_count(), note });

  if (savedConfig) {
    // An old config (before the flight controls) gets their default keys.
    const upgraded = app.load_config(savedConfig);
    if (upgraded) post({ type: "config", text: upgraded });
  }
  const smoke = params.get("smoke");
  if (["ribbon", "solid", "wire", "trail"].includes(smoke)) app.exec("smoke_style " + smoke, true);
  const timeScale = Number(params.get("timescale"));
  if (timeScale > 0) app.set_timescale(timeScale);
  if (params.get("enhanced") === "1") app.exec("enhanced 1", true);
  const mode = params.get("mode");
  if (["show", "classic", "airshow", "flight"].includes(mode)) app.exec("sim_mode " + mode, true);
  const camera = params.get("camera");
  if (["tower", "chase", "cockpit", "orbit", "free", "director"].includes(camera)) app.exec("cam_mode " + camera, true);
  const renderer = params.get("renderer");
  if (renderer === "gpu" || renderer === "software") app.exec("r_renderer " + renderer, true);
  if (params.get("exec")) app.exec(params.get("exec"), true);

  let cursor = null;
  let last = 0;
  // ?bench=SECS: frame intervals and engine time, reported once
  const benchSecs = Number(params.get("bench")) || 0;
  const bench = { warm: 120, start: 0, prev: 0, gaps: [], work: [] };
  function benchFrame(now, workMs) {
    if (!benchSecs || bench.done) return;
    if (bench.warm > 0) {
      bench.warm--;
      bench.prev = now;
      return;
    }
    if (!bench.start) bench.start = now;
    bench.gaps.push(now - bench.prev);
    bench.work.push(workMs);
    bench.prev = now;
    if (now - bench.start < benchSecs * 1000) return;
    bench.done = true;
    const n = bench.gaps.length;
    const sorted = [...bench.gaps].sort((a, b) => a - b);
    const sum = bench.gaps.reduce((a, b) => a + b, 0);
    const work = [...bench.work].sort((a, b) => a - b);
    const report = {
      size: `${w}x${h}`,
      backend: app.backend() || "canvas2d",
      frames: n,
      fps: (1000 * n) / sum,
      p50: sorted[Math.floor(n * 0.5)],
      p99: sorted[Math.floor(n * 0.99)],
      late: bench.gaps.filter((g) => g > (1000 / 120) * 1.5).length,
      workAvg: bench.work.reduce((a, b) => a + b, 0) / n,
      workP99: work[Math.floor(n * 0.99)],
    };
    post({ type: "bench", report });
  }
  const raf = self.requestAnimationFrame ? (f) => self.requestAnimationFrame(f) : (f) => setTimeout(() => f(performance.now()), 16);
  let lastAudio = 0;
  function tick(now) {
    raf(tick);
    const cap = app.fps_max();
    if (cap > 0 && now - last < 1000 / cap - 1) return;
    last = now;
    const t0 = performance.now();
    const onGpu = app.frame();
    const tiff = app.take_tiff();
    if (tiff) post({ type: "tiff", bytes: tiff.buffer }, [tiff.buffer]);
    const cfg = app.take_config();
    if (cfg) post({ type: "config", text: cfg });
    if (!onGpu) {
      const fw = app.width();
      const fh = app.height();
      let px = new Uint8ClampedArray(wasm.memory.buffer, app.rgba_ptr(), fw * fh * 4);
      // ImageData cannot wrap shared memory (threaded build): copy it out
      if (shared) px = px.slice();
      ctx.putImageData(new ImageData(px, fw, fh), 0, 0);
    }
    benchFrame(now, performance.now() - t0);
    // the sound mix, ~30 times a second (the page owns the AudioContext)
    if (now - lastAudio > 33) {
      lastAudio = now;
      const v = app.audio();
      post({ type: "audio", v }, [v.buffer]);
    }
    const want = app.wants_cursor();
    if (want !== cursor) {
      cursor = want;
      post({ type: "cursor", show: want });
    }
  }
  raf(tick);
  if (app.backend()) {
    loadAerialPhotos(app);
    loadDetailModels(app);
  }

  return {
    canvas,
    handle(m) {
      switch (m.type) {
        case "key":
          app.key(m.vk);
          if (m.text) app.text(m.text);
          break;
        case "keyup":
          app.key_up(m.vk);
          break;
        case "blur":
          app.blur();
          break;
        case "model":
          app.load_model(m.name, new Uint8Array(m.bytes));
          break;
        case "pad":
          if (m.pad) {
            const p = m.pad;
            app.pad(true, p.lx, p.ly, p.rx, p.ry, p.lt, p.rt, p.buttons);
          } else {
            app.pad(false, 0, 0, 0, 0, 0, 0, 0);
          }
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
