import { describe, expect, it } from "vitest";
import { integrateBodyRates } from "./attitude";

const DEG = 0x10000 / 360;
const level = () => ({ h: 0, p: 0, b: 0 });

function wrapDelta(a: number, b: number): number {
  let d = (a - b) & 0xffff;
  if (d > 0x8000) d -= 0x10000;
  return d;
}

describe("integrateBodyRates", () => {
  it("pure pitch from level raises pitch without heading or bank drift", () => {
    let a = level();
    for (let i = 0; i < 120; i++) a = integrateBodyRates(a, 0, 45, 0, 1 / 120);
    expect(Math.abs(wrapDelta(a.p, Math.round(45 * DEG)))).toBeLessThan(DEG); // within 1 degree
    expect(Math.abs(wrapDelta(a.h, 0))).toBeLessThan(DEG);
    expect(Math.abs(wrapDelta(a.b, 0))).toBeLessThan(DEG);
  });

  it("completes a full loop and returns near level", () => {
    let a = level();
    const steps = 480; // 4 seconds at 90 deg/s = 360 degrees
    for (let i = 0; i < steps; i++) a = integrateBodyRates(a, 0, 90, 0, 1 / 120);
    expect(Math.abs(wrapDelta(a.p, 0))).toBeLessThan(2 * DEG);
    expect(Math.abs(wrapDelta(a.b, 0))).toBeLessThan(2 * DEG);
  });

  it("body yaw at 90 degrees bank changes world pitch, not heading", () => {
    let a = { h: 0, p: 0, b: Math.round(90 * DEG) };
    for (let i = 0; i < 120; i++) a = integrateBodyRates(a, 30, 0, 0, 1 / 120);
    // yawing about the body up-axis while banked 90 deg pitches the nose in world terms
    expect(Math.abs(wrapDelta(a.p, 0))).toBeGreaterThan(10 * DEG);
  });

  it("matches direct Euler integration for small angles near level flight", () => {
    // Preserves existing handling feel: for level attitude and a single small
    // timestep, body-rate integration must be approximately equivalent to the
    // old direct h += yaw*dt, p += pitch*dt, b += roll*dt update.
    const dt = 1 / 120;
    const yawRateDeg = 12;
    const pitchRateDeg = -8;
    const rollRateDeg = 40;
    const a = integrateBodyRates(level(), yawRateDeg, pitchRateDeg, rollRateDeg, dt);

    const expectedH = Math.round(yawRateDeg * DEG * dt);
    const expectedP = Math.round(pitchRateDeg * DEG * dt);
    const expectedB = Math.round(rollRateDeg * DEG * dt);

    const tolerance = 3; // a few angle16 units per step
    expect(Math.abs(wrapDelta(a.h, expectedH))).toBeLessThanOrEqual(tolerance);
    expect(Math.abs(wrapDelta(a.p, expectedP))).toBeLessThanOrEqual(tolerance);
    expect(Math.abs(wrapDelta(a.b, expectedB))).toBeLessThanOrEqual(tolerance);
  });
});
