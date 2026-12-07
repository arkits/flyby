// Web worker hosting the FLYBY2 engine on an OffscreenCanvas, so the
// simulation and rendering never block the page.  See runtime.js.

import { start } from "./runtime.js";

let engine = null;
const queued = [];

self.onmessage = async (e) => {
  const m = e.data;
  if (m.type !== "init") {
    if (engine) engine.handle(m);
    else queued.push(m);
    return;
  }
  try {
    engine = await start({
      ...m,
      offscreen: true,
      post: (msg, transfer) => self.postMessage(msg, transfer || []),
    });
  } catch (err) {
    self.postMessage({ type: "fallback", reason: String(err) });
    return;
  }
  if (engine) for (const q of queued.splice(0)) engine.handle(q);
};
