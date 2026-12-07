import { describe, expect, test } from "vitest";
import { ScenarioSystem, scoreLanding } from "./scenario-system";

const runway = {
  runway: {
    key: "RW",
    tag: "RW",
    center: { x: 0, y: 0, z: 0 },
    heading: 0,
    width: 60,
    length: 3000,
    start: { x: 0, y: 0, z: -1500 },
    end: { x: 0, y: 0, z: 1500 },
  },
  lateralOffset: 2,
  distanceToThreshold: 100,
  headingErrorDeg: 1,
};

test("scoreLanding rewards a gentle aligned touchdown", () => {
  expect(scoreLanding(2, runway, false)).toEqual({
    sinkRate: 2,
    lateralOffset: 2,
    headingErrorDeg: 1,
    score: 82,
    grade: "good",
  });
});

describe("ScenarioSystem", () => {
  test("progresses from takeoff to airborne to landed", () => {
    const system = new ScenarioSystem();
    const base: any = { condition: "ok", linearVelocity: { x: 0, y: 0, z: 20 }, grounded: true };
    expect(
      system.update({ grounded: true, linearVelocity: base.linearVelocity }, base, runway).phase
    ).toBe("takeoff");
    const airborne = { ...base, grounded: false };
    expect(
      system.update({ grounded: true, linearVelocity: base.linearVelocity }, airborne, runway).phase
    ).toBe("airborne");
    const landed = { ...base, grounded: true };
    expect(
      system.update({ grounded: false, linearVelocity: { x: 0, y: -2, z: 40 } }, landed, runway)
        .phase
    ).toBe("landed");
    expect(system.snapshot().completed).toBe(true);
  });
});
