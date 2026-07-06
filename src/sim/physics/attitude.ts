// Body-rate attitude integration.
//
// Replaces direct Euler-rate addition on h/p/b (which required clamping pitch
// to avoid flipping through the vertical) with proper rotation of the
// aircraft's orthonormal basis by body-axis angular rates, then recovery of
// h/p/b from the rotated basis via the engine's own vectorToAngle. This lets
// the aircraft loop and turn correctly while banked.

import type { Attitude, Vec3 } from "../../types";
import { makeTrigonomy, rotFastLtoG, vectorToAngle } from "../../math";
import { wrapAngle16 } from "../../input";

const RAD_PER_DEG = Math.PI / 180;

function rotateAbout(v: Vec3, axis: Vec3, angleRad: number): Vec3 {
  // Rodrigues' rotation formula: v*cos + (axis x v)*sin + axis*(axis.v)*(1-cos)
  const c = Math.cos(angleRad);
  const s = Math.sin(angleRad);
  const dot = v.x * axis.x + v.y * axis.y + v.z * axis.z;
  return {
    x: v.x * c + (axis.y * v.z - axis.z * v.y) * s + axis.x * dot * (1 - c),
    y: v.y * c + (axis.z * v.x - axis.x * v.z) * s + axis.y * dot * (1 - c),
    z: v.z * c + (axis.x * v.y - axis.y * v.x) * s + axis.z * dot * (1 - c),
  };
}

function normalize(v: Vec3): Vec3 {
  const l = Math.hypot(v.x, v.y, v.z) || 1;
  return { x: v.x / l, y: v.y / l, z: v.z / l };
}

function dot(a: Vec3, b: Vec3): number {
  return a.x * b.x + a.y * b.y + a.z * b.z;
}

/**
 * Integrates the aircraft's attitude forward by one timestep given body-axis
 * angular rates (degrees/second), returning a new angle16 (0..0xffff)
 * h/p/b triple.
 *
 * yawRateDeg/pitchRateDeg/rollRateDeg follow the existing
 * vehicle.angularVelocity.{x,y,z} convention (yaw, pitch, roll respectively).
 */
export function integrateBodyRates(
  attitude: Attitude,
  yawRateDeg: number,
  pitchRateDeg: number,
  rollRateDeg: number,
  dt: number
): Attitude {
  const trig = makeTrigonomy(attitude);
  const forward: Vec3 = { x: 0, y: 0, z: 0 };
  const up: Vec3 = { x: 0, y: 0, z: 0 };
  const right: Vec3 = { x: 0, y: 0, z: 0 };
  rotFastLtoG(forward, { x: 0, y: 0, z: 1 }, trig);
  rotFastLtoG(up, { x: 0, y: 1, z: 0 }, trig);
  rotFastLtoG(right, { x: 1, y: 0, z: 0 }, trig);

  // Sign conventions below are derived from (and must match) rotFastLtoG /
  // vectorToAngle in src/math.ts, not assumed a priori:
  //  - heading increases as the forward vector rotates from +z toward -x,
  //    which is a rotation of -yaw (not +yaw) about the up axis;
  //  - pitch increases as the forward vector rotates from +z toward +y,
  //    which is a rotation of -pitch (not +pitch) about the right axis;
  //  - bank increases as the up vector rotates from +y toward -x (with right
  //    rotating from +x toward +y), which is a rotation of +roll about the
  //    forward axis.
  const yaw = -yawRateDeg * RAD_PER_DEG * dt;
  const pitch = -pitchRateDeg * RAD_PER_DEG * dt;
  const roll = rollRateDeg * RAD_PER_DEG * dt;

  let f = forward;
  let u = up;
  if (yaw !== 0) {
    f = rotateAbout(f, normalize(up), yaw);
  }
  if (pitch !== 0) {
    const r = normalize(right);
    f = rotateAbout(f, r, pitch);
    u = rotateAbout(u, r, pitch);
  }
  if (roll !== 0) {
    u = rotateAbout(u, normalize(f), roll);
  }

  f = normalize(f);
  // Re-orthonormalize: project out any component of up along the (possibly
  // rotated) forward axis before recovering angles.
  const fu = dot(u, f);
  u = normalize({ x: u.x - f.x * fu, y: u.y - f.y * fu, z: u.z - f.z * fu });

  const result: Attitude = { h: 0, p: 0, b: 0 };
  vectorToAngle(result, f, u);

  return {
    h: wrapAngle16(Math.round(result.h)),
    p: wrapAngle16(Math.round(result.p)),
    b: wrapAngle16(Math.round(result.b)),
  };
}
