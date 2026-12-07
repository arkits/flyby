// Host page for the standalone FLYBY2.exe port.
//
// FLYBY.C busy-waits inside PassedTime() (at least 0.02 s per frame), so the
// program runs in a worker that draws into an OffscreenCanvas; this page only
// forwards keys (as Windows virtual-key codes), window resizes, message
// boxes, and the TIFF the T key renders (downloaded as flyby.tif).  The window can be resized from its corner like the original.
//
// URL parameters:  ?seed=N        srand() seed (default: time(NULL), as the
//                                 original; the app calls rand() on the same
//                                 thread)
//                  ?timescale=X   the program's first argument
//                  ?renderer=gl   FLYBY2GL.exe (OpenGL 2D back end)

const win = document.getElementById("window");
const canvas = document.getElementById("screen");
const note = document.getElementById("note");
const params = new URLSearchParams(location.search);

function showNote(text) {
  win.style.display = "none";
  note.textContent = text;
  note.style.display = "block";
}

if (!canvas.transferControlToOffscreen) {
  showNote("This browser lacks OffscreenCanvas, which the standalone FLYBY2 port needs.");
} else {
  const offscreen = canvas.transferControlToOffscreen();
  const worker = new Worker(new URL("standalone-worker.js", import.meta.url), { type: "module" });
  const seedParam = params.get("seed");
  const seed = seedParam !== null ? Number(seedParam) >>> 0 : Math.floor(Date.now() / 1000) >>> 0;
  const timeScale = Number(params.get("timescale") || 0);
  const opengl = params.get("renderer") === "gl";
  if (opengl) document.title = "FLYBY (OpenGL)";

  worker.postMessage(
    { type: "init", canvas: offscreen, width: win.clientWidth, height: win.clientHeight, seed, timeScale, opengl },
    [offscreen],
  );

  worker.onmessage = (e) => {
    const m = e.data;
    if (m.type === "message") alert(m.text); // HtMessageBox
    else if (m.type === "tiff") {
      // BiRenderClose wrote the T key's render: hand it to the browser.
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([m.bytes], { type: "image/tiff" }));
      a.download = m.name;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 10000);
    } else if (m.type === "exited") showNote("FLYBY has exited. Reload the page to run it again.");
    else if (m.type === "error") showNote("FLYBY2 failed to start: " + m.text);
  };

  // WM_KEYDOWN: KeyboardEvent.keyCode is the Windows virtual-key code.
  window.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey) return;
    worker.postMessage({ type: "key", vk: e.keyCode });
    e.preventDefault();
  });

  // WM_SIZE
  new ResizeObserver(() => {
    worker.postMessage({ type: "resize", width: win.clientWidth, height: win.clientHeight });
  }).observe(win);

  canvas.focus();
}
