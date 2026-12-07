import { expect, test } from "vitest";
import { applyRenderPreset, qualitySettings } from "./render-quality";

test("qualitySettings keeps parity full resolution and disables enhancements", () => {
  expect(qualitySettings("parity")).toEqual({
    renderScale: 1,
    cloudMultiplier: 0,
    fogMultiplier: 0,
    shadowMultiplier: 0,
  });
});

test("overcast increases cloud coverage without mutating the source", () => {
  const source: any = {
    cloud: { density: 0.2, coverage: 0.1 },
    keyLight: { shadowStrength: 0.5, intensity: 1 },
    hemisphere: { intensity: 1 },
    fog: { density: 0.01, end: 1000 },
  };
  const result = applyRenderPreset(source, "max", "overcast");
  expect(result.cloud.coverage).toBe(0.82);
  expect(source.cloud.coverage).toBe(0.1);
});
