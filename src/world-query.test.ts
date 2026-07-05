import { describe, expect, it } from "vitest";

import type { Field, FieldRgn } from "./types";
import { WorldQueryService } from "./world-query";

function runwayRegion(overrides: Partial<FieldRgn> = {}): FieldRgn {
  return {
    id: 1,
    tag: '"RW"',
    min: { x: -30, y: -1500 },
    max: { x: 30, y: 1500 },
    pos: {
      p: { x: 92.86, y: 0, z: 19.84 },
      a: { h: 0, p: 0, b: 0 },
    },
    ...overrides,
  };
}

function createField(rgn: FieldRgn[] = [runwayRegion()]): Field {
  return {
    sky: { r: 0, g: 0, b: 0 },
    gnd: { r: 0, g: 0, b: 0 },
    srf: [],
    ter: [],
    pc2: [],
    plt: [],
    rgn,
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

  it("reports lateral offset for points off the centerline", () => {
    const service = new WorldQueryService(createField());
    const state = service.describeRunwayState({ x: 102.86, y: 0, z: -1200 }, 0);
    expect(state.lateralOffset).toBeCloseTo(10, 4);
  });

  it("computes signed heading error across the wraparound boundary", () => {
    const service = new WorldQueryService(createField());
    // Aircraft heading of -1000 (16-bit units) expressed as its positive wrapped value.
    const state = service.describeRunwayState({ x: 92.86, y: 0, z: -1200 }, 0x10000 - 1000);
    expect(state.headingErrorDeg).toBeCloseTo((-1000 / 0x10000) * 360, 4);
  });

  it("keeps heading error within +/-180 degrees at the wrap boundary", () => {
    const service = new WorldQueryService(createField());
    const state = service.describeRunwayState({ x: 92.86, y: 0, z: -1200 }, 0x8000 + 1);
    expect(state.headingErrorDeg).toBeLessThan(-179);
    expect(state.headingErrorDeg).toBeGreaterThan(-180);
  });

  it("selects the nearest runway when multiple are present", () => {
    const service = new WorldQueryService(
      createField([
        runwayRegion({ pos: { p: { x: 0, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } } }),
        runwayRegion({ pos: { p: { x: 1000, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } } }),
      ])
    );
    expect(service.describeRunwayState({ x: 0, y: 0, z: 0 }, 0).runway?.key).toBe("rw1");
    expect(service.describeRunwayState({ x: 1000, y: 0, z: 0 }, 0).runway?.key).toBe("rw2");
  });

  it("returns an infinite/null state when the field has no runways", () => {
    const service = new WorldQueryService(createField([]));
    const state = service.describeRunwayState({ x: 0, y: 0, z: 0 }, 0);
    expect(state.runway).toBeNull();
    expect(state.lateralOffset).toBe(Number.POSITIVE_INFINITY);
    expect(state.distanceToThreshold).toBe(Number.POSITIVE_INFINITY);
    expect(state.headingErrorDeg).toBe(0);
  });
});
