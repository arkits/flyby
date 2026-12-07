// Pure math helpers shared by the aircraft/car physics steppers.
// Extracted verbatim from game-runtime.ts (Task 6) — no behavior changes.

import type { Attitude, Vec3, VehicleState } from "../../types";
import { makeTrigonomy, rotFastLtoG, rotGtoL, vec3 } from "../../math";
import { wrapAngle16 } from "../../input";

const ANGLE16_PER_DEGREE = 0x10000 / 360;

export function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

export function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

export function expDamp(current: number, target: number, lambda: number, dt: number): number {
  const t = 1 - Math.exp(-lambda * dt);
  return lerp(current, target, t);
}

export function addVec3(a: Vec3, b: Vec3): Vec3 {
  return { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z };
}

export function mulVec3(value: Vec3, scalar: number): Vec3 {
  return { x: value.x * scalar, y: value.y * scalar, z: value.z * scalar };
}

export function dotVec3(a: Vec3, b: Vec3): number {
  return a.x * b.x + a.y * b.y + a.z * b.z;
}

export function lengthVec3(value: Vec3): number {
  return Math.hypot(value.x, value.y, value.z);
}

export function normalizeVec3(value: Vec3): Vec3 {
  const length = lengthVec3(value);
  if (length <= 1e-6) {
    return { x: 0, y: 0, z: 1 };
  }
  return {
    x: value.x / length,
    y: value.y / length,
    z: value.z / length,
  };
}

export function lerpVec3(a: Vec3, b: Vec3, t: number): Vec3 {
  return {
    x: lerp(a.x, b.x, t),
    y: lerp(a.y, b.y, t),
    z: lerp(a.z, b.z, t),
  };
}

export function degreesToAngle16(degrees: number): number {
  return degrees * ANGLE16_PER_DEGREE;
}

export function lerpAngle16(current: number, target: number, t: number): number {
  let delta = wrapAngle16(target - current);
  if (delta > 0x8000) {
    delta -= 0x10000;
  }
  return wrapAngle16(current + delta * t);
}

export function transformDirection(attitude: Attitude, local: Vec3): Vec3 {
  const world = vec3(0, 0, 0);
  rotFastLtoG(world, local, makeTrigonomy(attitude));
  return world;
}

export function flattenXZ(value: Vec3): Vec3 {
  return normalizeVec3({ x: value.x, y: 0, z: value.z });
}

export function localVelocity(linearVelocity: Vec3, attitude: Attitude): Vec3 {
  const local = vec3(0, 0, 0);
  rotGtoL(local, linearVelocity, attitude);
  return local;
}

// --- Shared world adapter ---

export interface ObstacleHit {
  point: Vec3;
  normal: Vec3;
  kind: "terrain" | "obstacle";
}

export interface PhysicsWorld {
  sampleGround(point: Vec3): { hit: boolean; height: number };
  // Raw raycast between two points; returns null (or a non-obstacle hit) when unblocked.
  resolveObstacle(from: Vec3, to: Vec3): ObstacleHit | null;
  constrainPointAboveGround(point: Vec3, clearance: number): Vec3;
  isOnRunway(point: Vec3): boolean;
}

// Moved from GameRuntime.resolveObstacleCollision. Mutates vehicle.linearVelocity
// (applying the same 0.18 / 0.1 damping) when the segment is blocked by an obstacle.
export function resolveObstacleCollision(
  vehicle: VehicleState,
  nextPosition: Vec3,
  clearance: number,
  world: PhysicsWorld
): Vec3 {
  const hit = world.resolveObstacle(vehicle.position, nextPosition);
  if (hit === null || hit.kind !== "obstacle") {
    return nextPosition;
  }

  vehicle.linearVelocity = {
    x: vehicle.linearVelocity.x * 0.18,
    y: Math.max(0, vehicle.linearVelocity.y * 0.1),
    z: vehicle.linearVelocity.z * 0.18,
  };
  return addVec3(hit.point, mulVec3(hit.normal, clearance));
}
