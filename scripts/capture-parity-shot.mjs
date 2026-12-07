import { chromium } from "playwright";

const targetUrl =
  process.argv[2] ??
  "http://127.0.0.1:4180/?app=scriptedFlyby&seed=1&scenario=runway&map=airport&quality=parity&captureTime=2";
const outputPath = process.argv[3] ?? "parity-shot-webgpu.png";
const waitMs = Number(process.argv[4] ?? "2000");
const captureTimeoutMs = 10_000;

const browser = await chromium.launch({
  headless: true,
  args: ["--enable-unsafe-webgpu", "--use-angle=metal", "--enable-features=Vulkan"],
});

try {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 720 },
  });

  page.on("console", (msg) => {
    console.log(`console:${msg.type()}: ${msg.text()}`);
  });

  await page.goto(targetUrl, { waitUntil: "networkidle" });
  await page.waitForFunction(
    () =>
      window.__flybyCapture !== undefined ||
      document.querySelector(".fault-overlay.is-visible") !== null ||
      document.querySelector(".mode-menu.is-visible") !== null,
    undefined,
    { timeout: captureTimeoutMs }
  );

  const runtimeState = await page.evaluate(() => ({
    capture: window.__flybyCapture ?? null,
    fault: document.querySelector(".fault-overlay.is-visible")?.textContent?.trim() ?? null,
    launcherVisible: document.querySelector(".mode-menu.is-visible") !== null,
  }));

  if (runtimeState.fault) {
    throw new Error(`FLYBY2 faulted before parity capture:\n${runtimeState.fault}`);
  }
  if (runtimeState.launcherVisible) {
    throw new Error(
      "Parity capture opened the launcher instead of scriptedFlyby. Add ?app=scriptedFlyby to the URL."
    );
  }
  if (runtimeState.capture === null) {
    throw new Error("Scripted flyby did not publish window.__flybyCapture before capture.");
  }

  const captureTimeParam = new URL(targetUrl).searchParams.get("captureTime");
  if (captureTimeParam !== null) {
    const requestedCaptureTime = Number(captureTimeParam);
    if (!Number.isFinite(requestedCaptureTime)) {
      throw new Error(`Invalid captureTime value: ${captureTimeParam}`);
    }
    const actualCaptureTime = runtimeState.capture.simulationTime;
    if (
      runtimeState.capture.paused !== true ||
      typeof actualCaptureTime !== "number" ||
      Math.abs(actualCaptureTime - requestedCaptureTime) > 0.000001
    ) {
      throw new Error(
        `Deterministic capture requested t=${requestedCaptureTime}, but runtime reported t=${String(actualCaptureTime)} (paused=${String(runtimeState.capture.paused)}).`
      );
    }
  }

  await page.waitForTimeout(Number.isFinite(waitMs) && waitMs >= 0 ? waitMs : 2000);
  await page.screenshot({ path: outputPath });

  const debugText = await page
    .locator("body")
    .innerText()
    .catch(() => "");
  const captureState = await page.evaluate(() => window.__flybyCapture ?? null);
  console.log(
    JSON.stringify({
      targetUrl,
      outputPath,
      waitMs,
      debugText,
      captureState,
    })
  );
} finally {
  await browser.close();
}
