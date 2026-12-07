import { describe, expect, it } from "vitest";
import { classifyTouchdown } from "./touchdown";

const gentle = {
  sinkRate: 2,
  groundSpeed: 45,
  bankDeg: 3,
  pitchDeg: 4,
  onRunway: true,
};

describe("classifyTouchdown", () => {
  it("accepts a gentle on-runway touchdown", () => {
    expect(classifyTouchdown(gentle)).toBe("landed");
  });
  it("crashes on hard sink rate", () => {
    expect(classifyTouchdown({ ...gentle, sinkRate: 9 })).toBe("crashed");
  });
  it("crashes on excessive bank", () => {
    expect(classifyTouchdown({ ...gentle, bankDeg: 30 })).toBe("crashed");
  });
  it("crashes nose-first", () => {
    expect(classifyTouchdown({ ...gentle, pitchDeg: -15 })).toBe("crashed");
  });
  it("crashes fast off-runway, allows slow off-runway", () => {
    expect(classifyTouchdown({ ...gentle, onRunway: false, groundSpeed: 40 })).toBe("crashed");
    expect(classifyTouchdown({ ...gentle, onRunway: false, groundSpeed: 20 })).toBe("landed");
  });
});
