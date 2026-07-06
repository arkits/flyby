import { describe, expect, it } from "vitest";
import type { VehicleCommand, VehicleSpec, VehicleState } from "../../types";
import type { PhysicsWorld } from "./aircraft-physics";
import { stepCarPhysics } from "./car-physics";

const CAR_SPEC: VehicleSpec = {
  key: "test-car",
  label: "Test Car",
  kind: "car",
  modelFile: "test.srf",
  mass: 820,
  inertia: { x: 1600, y: 900, z: 1500 },
  collisionHalfExtents: { x: 0.95, y: 0.7, z: 2.25 },
  camera: {
    chaseDistance: 10,
    chaseHeight: 3.5,
    chaseLead: 5,
    orbitDistance: 8.5,
    cockpitOffset: { x: 0, y: 1.05, z: 0.35 },
    damping: 8,
  },
  car: {
    engineForce: 10500,
    brakeForce: 14500,
    reverseForce: 5200,
    handbrakeForce: 3200,
    steerAngleDeg: 26,
    suspensionStiffness: 42000,
    suspensionDamping: 5200,
    rideHeight: 0.62,
    maxSpeed: 96,
    lateralGrip: 5.5,
    longitudinalGrip: 2.3,
    wheels: [
      { localPosition: { x: -0.85, y: -0.55, z: 1.65 }, radius: 0.34, suspensionRestLength: 0.28 },
      { localPosition: { x: 0.85, y: -0.55, z: 1.65 }, radius: 0.34, suspensionRestLength: 0.28 },
      { localPosition: { x: -0.82, y: -0.55, z: -1.35 }, radius: 0.36, suspensionRestLength: 0.3 },
      { localPosition: { x: 0.82, y: -0.55, z: -1.35 }, radius: 0.36, suspensionRestLength: 0.3 },
    ],
  },
};

function groundedCarFixture(): VehicleState {
  return {
    spec: CAR_SPEC,
    position: { x: 0, y: 0.62, z: 0 },
    attitude: { h: 0, p: 0, b: 0 },
    linearVelocity: { x: 0, y: 0, z: 0 },
    angularVelocity: { x: 0, y: 0, z: 0 },
    grounded: true,
    throttle: 0,
    brake: 0,
    steer: 0,
    boost: 0,
    engineRpm: 1200,
    gear: 1,
    stall: 0,
    aoaDeg: 0,
    wheelCompression: [0, 0, 0, 0],
    wheelGrounded: [true, true, true, true],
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

function throttleCommand(): VehicleCommand {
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

describe("stepCarPhysics", () => {
  it("drives forward under throttle on flat ground", () => {
    const v = groundedCarFixture();
    for (let i = 0; i < 60; i++) {
      stepCarPhysics(v, throttleCommand(), 1 / 120, flatWorld);
    }
    // Heading 0 means forward is -X, +Z (see forwardFlat in car-physics.ts).
    expect(v.linearVelocity.z).toBeGreaterThan(0);
    expect(v.position.z).toBeGreaterThan(0);
    expect(v.grounded).toBe(true);
  });

  it("stays put with no throttle, brake, or steer input", () => {
    const v = groundedCarFixture();
    stepCarPhysics(v, idleCommand(), 1 / 120, flatWorld);
    expect(v.linearVelocity.x).toBeCloseTo(0, 6);
    expect(v.linearVelocity.z).toBeCloseTo(0, 6);
  });

  it("offsets x/z position from an obstacle hit, but leaves velocity governed by the drag-integrated value", () => {
    // Note: in the original game-runtime.ts, resolveObstacleCollision's 0.18/0.1
    // velocity damping is applied to vehicle.linearVelocity as a side effect, but
    // stepCar/stepCarPhysics *unconditionally overwrites* linearVelocity afterwards
    // from the locally-integrated `newVelocity` — so for cars the obstacle damping
    // has no lasting effect on velocity, only on position. This test preserves that
    // exact (pre-existing) behavior rather than "fixing" it, per the pure-move brief.
    const v = groundedCarFixture();
    v.linearVelocity = { x: 5, y: 0, z: 20 };
    const blockedWorld: PhysicsWorld = {
      sampleGround: () => ({ hit: true, height: 0 }),
      resolveObstacle: () => ({
        point: { x: -1.5, y: 0.62, z: 1 },
        normal: { x: -1, y: 0, z: 0 },
        kind: "obstacle",
      }),
      constrainPointAboveGround: (point) => point,
      isOnRunway: () => true,
    };
    stepCarPhysics(v, idleCommand(), 1 / 120, blockedWorld);
    expect(v.position.x).toBeCloseTo(-1.5 + -1 * 1.5, 5);
    expect(v.position.z).toBeCloseTo(1, 5);
    // Velocity is only lightly drag-damped this frame, not obstacle-damped
    // (which would put z near 20 * 0.18 = 3.6 and x near 5 * 0.18 = 0.9).
    expect(v.linearVelocity.z).toBeGreaterThan(15);
    expect(v.linearVelocity.x).toBeGreaterThan(3);
    expect(v.linearVelocity.y).toBe(0);
  });
});
