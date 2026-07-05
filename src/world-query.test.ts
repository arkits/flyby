import { describe, expect, it } from "vitest";

import type { Field } from "./types";
import { WorldQueryService } from "./world-query";

function createField(): Field {
  return {
    sky: { r: 0, g: 0, b: 0 },
    gnd: { r: 0, g: 0, b: 0 },
    srf: [],
    ter: [],
    pc2: [],
    plt: [],
    rgn: [
      {
        id: 1,
        tag: '"RW"',
        min: { x: -30, y: -1500 },
        max: { x: 30, y: 1500 },
        pos: {
          p: { x: 92.86, y: 0, z: 19.84 },
          a: { h: 0, p: 0, b: 0 },
        },
      },
    ],
    fld: [],
  };
}

describe("WorldQueryService runway helpers", () => {
  it("builds runway definitions from quoted RW tags", () => {
    const service = new WorldQueryService(createField());
    expect(service.runways).toHaveLength(1);
    expect(service.runways[0].tag).toBe("RW");
    expect(service.runways[0].center.x).toBeCloseTo(92.86, 4);
    expect(service.runways[0].length).toBeCloseTo(3000, 4);
  });

  it("describes runway-relative state for points on the centerline", () => {
    const service = new WorldQueryService(createField());
    const state = service.describeRunwayState({ x: 92.86, y: 0, z: -1200 }, 0);
    expect(state.runway?.key).toBe("rw1");
    expect(state.lateralOffset).toBeCloseTo(0, 4);
    expect(state.distanceToThreshold).toBeCloseTo(280.16, 2);
    expect(state.headingErrorDeg).toBeCloseTo(0, 4);
  });
});
