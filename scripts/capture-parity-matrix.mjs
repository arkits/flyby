import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";
import { dirname, join, resolve } from "node:path";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const captureScript = join(root, "scripts/capture-parity-shot.mjs");
const baseUrl = process.argv[2] ?? "http://127.0.0.1:4180/";
const outputDir = resolve(process.argv[3] ?? "/tmp/flyby-parity-matrix");

function parseInf(path) {
  const lines = readFileSync(path, "utf8")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  const value = (command) => lines.find((line) => line.startsWith(`${command} `))?.split(/\s+/)[1];
  return {
    field: value("FIELD")?.split(/[\\/]/).at(-1)?.toLowerCase(),
    altitude: Number.parseFloat(value("ALTITUDE")),
    smoke: lines.find((line) => line.endsWith("SMOKE")) ?? null,
    aircraft: lines
      .filter((line) => line.startsWith("AIRCRAFT "))
      .map((line) => line.split(/\s+/)[1].split(/[\\/]/).at(-1).toLowerCase()),
  };
}

const originalFlyby2S = parseInf(join(root, "FLYBY2/flyby2_s/FLYBY2_S.INF"));
const browserConfig = parseInf(join(root, "public/data/flyby.inf"));
const flyby2SourceAudit = {
  fieldMatches: browserConfig.field === originalFlyby2S.field,
  altitudeMatches: browserConfig.altitude === originalFlyby2S.altitude,
  smokeMatches: browserConfig.smoke === originalFlyby2S.smoke,
  aircraftMatches:
    JSON.stringify(browserConfig.aircraft) === JSON.stringify(originalFlyby2S.aircraft),
  aircraftAssetsPresent: browserConfig.aircraft.every((file) =>
    existsSync(join(root, "public/data", file))
  ),
  aircraftCount: browserConfig.aircraft.length,
};
if (Object.values(flyby2SourceAudit).some((value) => value === false)) {
  throw new Error(`FLYBY2_S source audit failed: ${JSON.stringify(flyby2SourceAudit, null, 2)}`);
}

const cases = [
  { key: "straight", maneuver: "straight", captureTime: 5, expectedPrimitive: "AHEAD" },
  { key: "roll", maneuver: "roll", captureTime: 4, expectedPrimitive: "BANK" },
  { key: "loop", maneuver: "loop", captureTime: 9, expectedPrimitive: "PITCH" },
  { key: "climb", maneuver: "climb", captureTime: 5.28, expectedPrimitive: "PITCH" },
  { key: "eight", maneuver: "eight", captureTime: 13, expectedPrimitive: "PITCH" },
  { key: "turn360", maneuver: "turn360", captureTime: 8.9, expectedPrimitive: "TURN" },
  {
    key: "signal",
    maneuver: "straight",
    scenario: "signal",
    captureTime: 2,
    expectedPrimitive: "AHEAD",
  },
  {
    key: "flyby2-s",
    mode: "flyby2_s",
    maneuver: "straight",
    captureTime: 5,
    expectedPrimitive: "AHEAD",
    expectedSmokeType: 1,
  },
  {
    key: "lod-near-far",
    maneuver: "straight",
    validationField: "lod-validation.fld",
    captureTime: 2,
    expectedPrimitive: "AHEAD",
    expectedLodChunks: 2,
    expectedVisibleLodChunks: 1,
  },
  {
    key: "smoke-ribbon",
    maneuver: "loop",
    scenario: "smoke_ribbon",
    captureTime: 9,
    expectedPrimitive: "PITCH",
    expectedSmokeType: 1,
    requireSmokePath: true,
  },
  {
    key: "smoke-wire",
    maneuver: "loop",
    scenario: "smoke_wire",
    captureTime: 9,
    expectedPrimitive: "PITCH",
    expectedSmokeType: 2,
    requireSmokePath: true,
  },
  {
    key: "smoke-trail",
    maneuver: "loop",
    scenario: "smoke_trail",
    captureTime: 9,
    expectedPrimitive: "PITCH",
    expectedSmokeType: 4,
    requireSmokePath: true,
  },
  {
    key: "smoke-solid",
    maneuver: "loop",
    scenario: "smoke_solid",
    captureTime: 9,
    expectedPrimitive: "PITCH",
    expectedSmokeType: 8,
    requireSmokePath: true,
  },
];

mkdirSync(outputDir, { recursive: true });

const results = cases.map((captureCase) => {
  const url = new URL(baseUrl);
  url.search = new URLSearchParams({
    app: "scriptedFlyby",
    mode: captureCase.mode ?? "flyby2",
    map: "airport",
    quality: "parity",
    seed: "1",
    scenario: captureCase.scenario ?? "runway",
    aircraft: "9",
    maneuver: captureCase.maneuver,
    captureTime: String(captureCase.captureTime),
    ...(captureCase.validationField ? { validationField: captureCase.validationField } : {}),
  }).toString();

  const outputPath = join(outputDir, `${captureCase.key}.png`);
  const child = spawnSync(process.execPath, [captureScript, url.href, outputPath, "0"], {
    cwd: root,
    encoding: "utf8",
  });
  if (child.status !== 0) {
    throw new Error(
      `Capture failed for ${captureCase.key}:\n${child.stderr || child.stdout || "unknown error"}`
    );
  }

  const jsonLine = child.stdout
    .trim()
    .split("\n")
    .findLast((line) => line.startsWith("{"));
  if (!jsonLine) {
    throw new Error(`Capture for ${captureCase.key} did not emit JSON metadata.`);
  }
  const metadata = JSON.parse(jsonLine);
  const state = metadata.captureState;
  if (
    state?.mode !== (captureCase.mode ?? "flyby2") ||
    state?.map !== "airport" ||
    state?.seed !== 1 ||
    state?.aircraftIndex !== 9 ||
    state?.maneuver !== captureCase.expectedPrimitive ||
    (captureCase.expectedSmokeType !== undefined &&
      state?.smokeType !== captureCase.expectedSmokeType) ||
    (captureCase.requireSmokePath === true && state?.smoke?.primary <= 0) ||
    (captureCase.expectedLodChunks !== undefined &&
      (state?.renderer?.lodChunks !== captureCase.expectedLodChunks ||
        state?.renderer?.visibleLodChunks !== captureCase.expectedVisibleLodChunks)) ||
    state?.paused !== true ||
    Math.abs(state?.simulationTime - captureCase.captureTime) > 0.000001
  ) {
    throw new Error(
      `Capture state mismatch for ${captureCase.key}: ${JSON.stringify(state, null, 2)}`
    );
  }

  return {
    case: captureCase.key,
    maneuver: captureCase.maneuver,
    scenario: captureCase.scenario ?? "runway",
    mode: captureCase.mode ?? "flyby2",
    expectedPrimitive: captureCase.expectedPrimitive,
    captureTime: captureCase.captureTime,
    url: url.href,
    outputPath,
    sha256: createHash("sha256").update(readFileSync(outputPath)).digest("hex"),
    captureState: state,
  };
});

const reportPath = join(outputDir, "matrix.json");
writeFileSync(
  reportPath,
  `${JSON.stringify({ generatedAt: new Date().toISOString(), flyby2SourceAudit, results }, null, 2)}\n`
);
console.log(
  JSON.stringify(
    {
      outputDir,
      reportPath,
      cases: results.length,
      flyby2SourceAudit,
      results: results.map((result) => ({
        case: result.case,
        captureTime: result.captureTime,
        primitive: result.expectedPrimitive,
        sha256: result.sha256,
      })),
    },
    null,
    2
  )
);
