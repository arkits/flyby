import { describe, expect, it } from "vitest";
import type { VehicleCommand, VehicleSpec, VehicleState } from "../../types";
import { stepAircraftPhysics, type PhysicsWorld } from "./aircraft-physics";

const AIRCRAFT_SPEC: VehicleSpec = {
  key: "test-aircraft",
  label: "Test Aircraft",
  kind: "aircraft",
  modelFile: "test.srf",
  mass: 12000,
  inertia: { x: 4800, y: 3600, z: 5200 },
  collisionHalfExtents: { x: 7.5, y: 2.8, z: 8.5 },
  camera: {
    chaseDistance: 52,
    chaseHeight: 15,
    chaseLead: 18,
    orbitDistance: 46,
    cockpitOffset: { x: 0, y: 2.1, z: 2.3 },
    damping: 5.5,
  },
  aircraft: {
    minSpeed: 40,
    cruiseSpeed: 110,
    maxSpeed: 230,
    thrust: 150000,
    boostThrust: 55000,
    liftPower: 12,
    drag: 0.045,
    sideDrag: 0.22,
    pitchRate: 68,
    rollRate: 120,
    yawRate: 35,
    stallSpeed: 55,
    stallAngleDeg: 16,
  },
};

function airborneAircraftFixture(): VehicleState {
  return {
    spec: AIRCRAFT_SPEC,
    position: { x: 0, y: 300, z: 0 },
    attitude: { h: 0, p: 0, b: 0 },
    linearVelocity: { x: 0, y: 0, z: 60 },
    angularVelocity: { x: 0, y: 0, z: 0 },
    grounded: false,
    throttle: 0,
    brake: 0,
    steer: 0,
    boost: 0,
    engineRpm: 4500,
    gear: 1,
    stall: 0,
    aoaDeg: 0,
    wheelCompression: [],
    wheelGrounded: [],
    condition: "ok",
  };
}

function idleCommand(): VehicleCommand {
  return {
    throttle: 0,
    brake: 0,
    steer: 0,
    pitch: 0,
    roll: 0,
    yaw: 0,
    handbrake: 0,
    boost: 0,
    reset: false,
  };
}

function fullThrottleCommand(): VehicleCommand {
  return {
    throttle: 1,
    brake: 0,
    steer: 0,
    pitch: 0,
    roll: 0,
    yaw: 0,
    handbrake: 0,
    boost: 0,
    reset: false,
  };
}

const flatWorld: PhysicsWorld = {
  sampleGround: () => ({ hit: true, height: 0 }),
  resolveObstacle: () => null,
  constrainPointAboveGround: (point) => point,
  isOnRunway: () => true,
};

describe("stepAircraftPhysics", () => {
  it("full throttle accelerates a level aircraft forward", () => {
    const v = airborneAircraftFixture();
    const before = v.linearVelocity.z;
    for (let i = 0; i < 120; i++) {
      stepAircraftPhysics(v, fullThrottleCommand(), 1 / 120, flatWorld);
    }
    expect(v.linearVelocity.z).toBeGreaterThan(before);
    expect(v.throttle).toBeGreaterThan(0);
  });

  it("clamps to the ground floor and zeroes sink rate when grounded", () => {
    const v = airborneAircraftFixture();
    v.position.y = 5;
    v.linearVelocity = { x: 0, y: -30, z: 60 };
    stepAircraftPhysics(v, idleCommand(), 1 / 120, flatWorld);
    expect(v.position.y).toBe(6);
    expect(v.linearVelocity.y).toBe(0);
    expect(v.grounded).toBe(true);
  });

  it("leaves the vehicle airborne and falling when well above the ground floor", () => {
    const v = airborneAircraftFixture();
    v.linearVelocity = { x: 0, y: -5, z: 60 };
    stepAircraftPhysics(v, idleCommand(), 1 / 120, flatWorld);
    expect(v.grounded).toBe(false);
    expect(v.position.y).toBeLessThan(300);
  });

  it("routes obstacle collisions through the world adapter, damping velocity and offsetting position", () => {
    const v = airborneAircraftFixture();
    v.position = { x: 0, y: 300, z: 0 };
    v.linearVelocity = { x: 10, y: 20, z: 60 };
    const preHitSpeed = Math.hypot(v.linearVelocity.x, v.linearVelocity.y, v.linearVelocity.z);
    const blockedWorld: PhysicsWorld = {
      sampleGround: () => ({ hit: true, height: 0 }),
      resolveObstacle: () => ({
        point: { x: 0, y: 300, z: 1 },
        normal: { x: 0, y: 0, z: -1 },
        kind: "obstacle",
      }),
      constrainPointAboveGround: (point) => point,
      isOnRunway: () => true,
    };
    stepAircraftPhysics(v, idleCommand(), 1 / 120, blockedWorld);
    // Position is derived directly from the hit point + normal * clearance,
    // independent of the velocity/force integration this frame.
    expect(v.position).toEqual({ x: 0, y: 300, z: 1 - 3.5 });
    // The 0.18 / 0.1 obstacle damping factors sharply cut the resulting speed.
    const postHitSpeed = Math.hypot(v.linearVelocity.x, v.linearVelocity.y, v.linearVelocity.z);
    expect(postHitSpeed).toBeLessThan(preHitSpeed * 0.3);
    expect(v.linearVelocity.y).toBeGreaterThanOrEqual(0);
  });

  it("crashes on a steep dive into flat ground and zeroes velocity", () => {
    const v = airborneAircraftFixture();
    v.position.y = 5;
    v.linearVelocity = { x: 0, y: -50, z: 60 };
    stepAircraftPhysics(v, idleCommand(), 1 / 120, flatWorld);
    expect(v.grounded).toBe(true);
    expect(v.condition).toBe("crashed");
    expect(v.linearVelocity).toEqual({ x: 0, y: 0, z: 0 });
    expect(v.angularVelocity).toEqual({ x: 0, y: 0, z: 0 });
  });

  it("leaves condition ok on a gentle on-runway touchdown", () => {
    const v = airborneAircraftFixture();
    v.position.y = 5;
    v.linearVelocity = { x: 0, y: -2, z: 20 };
    stepAircraftPhysics(v, idleCommand(), 1 / 120, flatWorld);
    expect(v.grounded).toBe(true);
    expect(v.condition).toBe("ok");
  });

  it("two aircraft step independently through the same pure function", () => {
    const a = airborneAircraftFixture();
    const b = airborneAircraftFixture();
    b.position.x += 200;
    stepAircraftPhysics(a, fullThrottleCommand(), 1 / 120, flatWorld);
    stepAircraftPhysics(b, idleCommand(), 1 / 120, flatWorld);
    expect(a.position.x).not.toBe(b.position.x);
    expect(a.throttle).not.toBe(b.throttle);
  });
});
