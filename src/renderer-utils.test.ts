import { describe, it, expect } from "vitest";
import type { PosAtt, Terrain, Pc2Object, Axis, MapEnvironment } from "./types";
import {
  isFiniteVec3,
  isValidPosAtt,
  isWithinLod,
  distanceSquared,
  terrainBlockIndex,
  terrainPoint,
  createPrimitiveBuckets,
  isPc2ObjectVisible,
  buildGroundRingGeometry,
  buildFrameUniformTemplate,
} from "./renderer";
import { vec3, makeTrigonomy, getStdProjection } from "./math";

const TEST_ENV: MapEnvironment = {
  key: "airport",
  sky: {
    mode: "clear",
    topColor: { r: 0.1, g: 0.11, b: 0.12 },
    horizonColor: { r: 0.2, g: 0.21, b: 0.22 },
    bottomColor: { r: 0.3, g: 0.31, b: 0.32 },
    curve: 0.4,
    glow: 0.5,
  },
  keyLight: {
    direction: { x: 0.6, y: 0.61, z: 0.62 },
    intensity: 0.7,
    color: { r: 0.8, g: 0.81, b: 0.82 },
    shadowStrength: 0.9,
  },
  hemisphere: {
    skyColor: { r: 1.1, g: 1.11, b: 1.12 },
    groundColor: { r: 1.2, g: 1.21, b: 1.22 },
    intensity: 1.3,
    balance: 1.4,
  },
  fog: {
    color: { r: 1.5, g: 1.51, b: 1.52 },
    start: 1.6,
    end: 1.7,
    density: 1.8,
    heightFalloff: 1.9,
  },
  cloud: {
    color: { r: 2.1, g: 2.11, b: 2.12 },
    shadowColor: { r: 2.2, g: 2.21, b: 2.22 },
    coverage: 2.3,
    softness: 2.4,
    scale: 2.5,
    bandScale: 2.6,
    speed: 2.7,
    density: 2.8,
    height: 2.9,
  },
  ground: {
    primary: { r: 3.1, g: 3.11, b: 3.12 },
    secondary: { r: 3.2, g: 3.21, b: 3.22 },
    accent: { r: 3.3, g: 3.31, b: 3.32 },
    paved: { r: 3.4, g: 3.41, b: 3.42 },
    detailScale: 3.5,
    breakupScale: 3.6,
    stripScale: 3.7,
    patchScale: 3.8,
    pavementBias: 3.9,
    shoulderDepth: 4.0,
  },
  emissive: {
    color: { r: 4.1, g: 4.11, b: 4.12 },
    strength: 4.2,
    threshold: 4.3,
    saturationBoost: 4.4,
  },
};

describe("isFiniteVec3", () => {
  it("returns true for valid Vec3", () => {
    expect(isFiniteVec3(vec3(1, 2, 3))).toBe(true);
    expect(isFiniteVec3(vec3(0, 0, 0))).toBe(true);
    expect(isFiniteVec3(vec3(-1.5, 2.5, 0))).toBe(true);
  });

  it("returns false for null/undefined", () => {
    expect(isFiniteVec3(null)).toBe(false);
    expect(isFiniteVec3(undefined)).toBe(false);
  });

  it("returns false for non-finite components", () => {
    expect(isFiniteVec3({ x: Infinity, y: 0, z: 0 })).toBe(false);
    expect(isFiniteVec3({ x: 0, y: NaN, z: 0 })).toBe(false);
    expect(isFiniteVec3({ x: 0, y: 0, z: Infinity })).toBe(false);
  });
});

describe("isValidPosAtt", () => {
  it("returns true for valid PosAtt", () => {
    const pos: PosAtt = { p: vec3(1, 2, 3), a: { h: 0, p: 0, b: 0 } };
    expect(isValidPosAtt(pos)).toBe(true);
  });

  it("returns false for null/undefined", () => {
    expect(isValidPosAtt(null)).toBe(false);
    expect(isValidPosAtt(undefined)).toBe(false);
  });

  it("returns false for invalid position", () => {
    expect(isValidPosAtt({ p: { x: Infinity, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } })).toBe(false);
  });

  it("returns false for invalid attitude", () => {
    expect(isValidPosAtt({ p: vec3(0, 0, 0), a: { h: NaN, p: 0, b: 0 } })).toBe(false);
    expect(isValidPosAtt({ p: vec3(0, 0, 0), a: { h: 0, p: Infinity, b: 0 } })).toBe(false);
    expect(isValidPosAtt({ p: vec3(0, 0, 0), a: { h: 0, p: 0, b: Infinity } })).toBe(false);
  });
});

describe("distanceSquared", () => {
  it("returns 0 for same point", () => {
    expect(distanceSquared(vec3(1, 2, 3), vec3(1, 2, 3))).toBe(0);
  });

  it("computes squared Euclidean distance", () => {
    expect(distanceSquared(vec3(0, 0, 0), vec3(3, 4, 0))).toBe(25);
    expect(distanceSquared(vec3(1, 1, 1), vec3(4, 5, 1))).toBe(9 + 16);
  });

  it("handles negative coordinates", () => {
    expect(distanceSquared(vec3(-1, -2, -3), vec3(1, 2, 3))).toBe(4 + 16 + 36);
  });
});

describe("isWithinLod", () => {
  it("returns true when within LOD distance", () => {
    const pos: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    const eye: PosAtt = { p: vec3(100, 0, 0), a: { h: 0, p: 0, b: 0 } };
    expect(isWithinLod(pos, 200, eye)).toBe(true);
  });

  it("returns false when outside LOD distance", () => {
    const pos: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    const eye: PosAtt = { p: vec3(100, 0, 0), a: { h: 0, p: 0, b: 0 } };
    expect(isWithinLod(pos, 50, eye)).toBe(false);
  });

  it("returns false for invalid inputs", () => {
    const eye: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    expect(isWithinLod(null!, 100, eye)).toBe(false);
    expect(isWithinLod({ p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } }, 100, null!)).toBe(false);
  });

  it("returns true for infinite LOD distance", () => {
    const pos: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    const eye: PosAtt = { p: vec3(10000, 0, 0), a: { h: 0, p: 0, b: 0 } };
    expect(isWithinLod(pos, Infinity, eye)).toBe(true);
  });

  it("returns true when exactly at LOD distance", () => {
    const pos: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    const eye: PosAtt = { p: vec3(100, 0, 0), a: { h: 0, p: 0, b: 0 } };
    expect(isWithinLod(pos, 100, eye)).toBe(true);
  });

  it("returns true for zero LOD distance when at same position", () => {
    const pos: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    const eye: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    expect(isWithinLod(pos, 0, eye)).toBe(true);
  });

  it("handles negative LOD distance as zero", () => {
    const pos: PosAtt = { p: vec3(100, 0, 0), a: { h: 0, p: 0, b: 0 } };
    const eye: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    expect(isWithinLod(pos, -50, eye)).toBe(false);
  });
});

describe("terrainBlockIndex", () => {
  const ter: Terrain = {
    xSiz: 10,
    zSiz: 20,
    xWid: 10,
    zWid: 5,
    blocks: [],
    side: [0, 0, 0, 0],
    sdCol: [],
  };

  it("computes correct flat index", () => {
    expect(terrainBlockIndex(ter, 0, 0)).toBe(0);
    expect(terrainBlockIndex(ter, 1, 0)).toBe(1);
    expect(terrainBlockIndex(ter, 0, 1)).toBe(11);
  });
});

describe("terrainPoint", () => {
  it("computes world-space coordinates from grid indices", () => {
    const ter: Terrain = {
      xSiz: 10,
      zSiz: 20,
      xWid: 10,
      zWid: 5,
      blocks: Array.from({ length: 11 * 21 }, () => ({ y: 5, lup: 0, col: [], vis: [1, 1] })),
      side: [0, 0, 0, 0],
      sdCol: [],
    };
    const p = terrainPoint(ter, 3, 0);
    expect(p.x).toBeCloseTo(30);
    expect(p.z).toBeCloseTo(0);
  });
});

describe("createPrimitiveBuckets", () => {
  it("creates empty buckets", () => {
    const buckets = createPrimitiveBuckets();
    expect(buckets.lit).toEqual([]);
    expect(buckets.unlit).toEqual([]);
    expect(buckets.lines).toEqual([]);
    expect(buckets.points).toEqual([]);
  });
});

describe("isPc2ObjectVisible", () => {
  it("returns true for object within visibility distance", () => {
    const obj: Pc2Object = {
      type: "PLG",
      color: { r: 1, g: 0, b: 0 },
      visiDist: 100,
      vertices: [],
      center: { x: 0, y: 0 },
    };
    const pc2Axs: Axis = {
      p: vec3(0, 0, 0),
      a: { h: 0, p: 0, b: 0 },
      t: makeTrigonomy({ h: 0, p: 0, b: 0 }),
    };
    const eyeAxs: Axis = {
      p: vec3(0, 0, 0),
      a: { h: 0, p: 0, b: 0 },
      t: makeTrigonomy({ h: 0, p: 0, b: 0 }),
    };
    expect(isPc2ObjectVisible(obj, pc2Axs, eyeAxs, 0)).toBe(true);
  });

  it("returns false for object outside visibility distance", () => {
    const obj: Pc2Object = {
      type: "PLG",
      color: { r: 1, g: 0, b: 0 },
      visiDist: 10,
      vertices: [],
      center: { x: 100, y: 0 },
    };
    const pc2Axs: Axis = {
      p: vec3(0, 0, 0),
      a: { h: 0, p: 0, b: 0 },
      t: makeTrigonomy({ h: 0, p: 0, b: 0 }),
    };
    const eyeAxs: Axis = {
      p: vec3(0, 0, 0),
      a: { h: 0, p: 0, b: 0 },
      t: makeTrigonomy({ h: 0, p: 0, b: 0 }),
    };
    expect(isPc2ObjectVisible(obj, pc2Axs, eyeAxs, 0)).toBe(false);
  });
});

describe("buildGroundRingGeometry", () => {
  it("returns empty Float32Array for edge-case positions", () => {
    const eye: PosAtt = { p: vec3(0, 0, 0), a: { h: 0, p: 0, b: 0 } };
    const result = buildGroundRingGeometry(eye, { r: 0.5, g: 0.5, b: 0.5 });
    expect(result).toBeInstanceOf(Float32Array);
    expect(result.length).toBeGreaterThan(0);
  });
});

describe("buildFrameUniformTemplate", () => {
  it("writes frame data once and leaves the model slot zeroed", () => {
    const viewProj = new Float32Array(16).fill(2);
    const eye = { p: { x: 1, y: 2, z: 3 }, a: { h: 0, p: 0, b: 0 } };
    const prj = getStdProjection(640, 480);
    const template = buildFrameUniformTemplate(viewProj, eye, prj, TEST_ENV, 640, 480);
    expect(template.length).toBe(140);
    expect(Array.from(template.subarray(0, 16))).toEqual(Array(16).fill(2));
    expect(Array.from(template.subarray(16, 32))).toEqual(Array(16).fill(0));
    // eye position lands at floats 44..47
    expect(template[44]).toBe(1);
    expect(template[45]).toBe(2);
    expect(template[46]).toBe(3);
  });
});
