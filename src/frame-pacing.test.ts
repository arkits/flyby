import { describe, expect, it } from "vitest";
import { planFrameSteps } from "./frame-pacing";

describe("planFrameSteps", () => {
  it("takes no step when a full slice has not elapsed", () => {
    expect(planFrameSteps(0.015, 0.02, 5)).toEqual({
      steps: 0,
      remainder: 0.015,
      overloaded: false,
    });
  });

  it("takes one step per accepted slice and keeps the remainder", () => {
    const plan = planFrameSteps(0.05, 0.02, 5);
    expect(plan.steps).toBe(2);
    expect(plan.remainder).toBeCloseTo(0.01, 10);
    expect(plan.overloaded).toBe(false);
  });

  it("caps runaway accumulation and sheds the excess", () => {
    const plan = planFrameSteps(1.0, 0.02, 5);
    expect(plan.steps).toBe(5);
    expect(plan.remainder).toBeLessThan(0.02);
    expect(plan.overloaded).toBe(true);
  });
});
