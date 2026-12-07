// Pure aircraft physics step, extracted verbatim from GameRuntime.stepAircraft (Task 6).

import type { VehicleCommand, VehicleState } from "../../types";
import {
  addVec3,
  clamp,
  expDamp,
  lengthVec3,
  lerp,
  localVelocity,
  mulVec3,
  normalizeVec3,
  resolveObstacleCollision,
  transformDirection,
  type PhysicsWorld,
} from "./physics-math";
import { integrateBodyRates } from "./attitude";
import { classifyTouchdown } from "./touchdown";

export type { PhysicsWorld } from "./physics-math";

const RAD_TO_DEG = 180 / Math.PI;
const ANGLE16_PER_DEGREE = 0x10000 / 360;

// Converts an angle16 value (0..0xffff, wrapping) to signed degrees in [-180, 180).
function angle16ToSignedDeg(angle16: number): number {
  let wrapped = angle16 % 0x10000;
  if (wrapped < 0) wrapped += 0x10000;
  if (wrapped >= 0x8000) wrapped -= 0x10000;
  return wrapped / ANGLE16_PER_DEGREE;
}

export function stepAircraftPhysics(
  vehicle: VehicleState,
  command: VehicleCommand,
  dt: number,
  world: PhysicsWorld
): void {
  const spec = vehicle.spec.aircraft;
  if (!spec) return;

  const localVel = localVelocity(vehicle.linearVelocity, vehicle.attitude);
  const speed = lengthVec3(vehicle.linearVelocity);
  const forwardSpeed = localVel.z;
  const aoaDeg = Math.atan2(-localVel.y, Math.max(8, Math.abs(forwardSpeed))) * RAD_TO_DEG;
  const stallByAngle = clamp((Math.abs(aoaDeg) - spec.stallAngleDeg) / spec.stallAngleDeg, 0, 1);
  const stallBySpeed = clamp((spec.stallSpeed - forwardSpeed) / spec.stallSpeed, 0, 1);
  const stall = Math.max(stallByAngle, stallBySpeed);
  const controlAuthority = 1 - stall * 0.7;
  const configuration = vehicle.configuration;
  const flapFactor = configuration?.flaps ?? 0;
  const gearDrag = configuration?.gearDown ? 0.018 : 0;
  const airbrakeDrag = (configuration?.airbrake ?? 0) * 0.08;

  vehicle.throttle = clamp(lerp(vehicle.throttle, command.throttle, dt * 2.5), 0, 1);
  vehicle.boost = command.boost;
  vehicle.brake = command.brake;

  const targetYawRate = command.yaw * spec.yawRate * controlAuthority;
  const targetPitchRate = command.pitch * spec.pitchRate * controlAuthority;
  const targetRollRate = command.roll * spec.rollRate * controlAuthority;
  vehicle.angularVelocity.x = expDamp(vehicle.angularVelocity.x, targetYawRate, 5, dt);
  vehicle.angularVelocity.y = expDamp(vehicle.angularVelocity.y, targetPitchRate, 5, dt);
  vehicle.angularVelocity.z = expDamp(vehicle.angularVelocity.z, targetRollRate, 6, dt);

  const nextAttitude = integrateBodyRates(
    vehicle.attitude,
    vehicle.angularVelocity.x,
    vehicle.angularVelocity.y,
    vehicle.angularVelocity.z,
    dt
  );
  vehicle.attitude.h = nextAttitude.h;
  vehicle.attitude.p = nextAttitude.p;
  vehicle.attitude.b = nextAttitude.b;

  const thrust = spec.thrust * vehicle.throttle + spec.boostThrust * vehicle.boost;
  const liftScale = clamp(1 - stall * 0.9 + flapFactor * 0.12, 0.08, 1.25);
  const effectiveDrag = spec.drag + flapFactor * 0.008 + gearDrag + airbrakeDrag;
  const localForce = {
    x: -localVel.x * spec.sideDrag * Math.max(16, speed),
    y: forwardSpeed * forwardSpeed * spec.liftPower * liftScale - localVel.y * effectiveDrag * 180,
    z: thrust - Math.sign(localVel.z || 1) * localVel.z * localVel.z * effectiveDrag * 180,
  };
  if (stall > 0.2) {
    localForce.y -= stall * 36000;
  }

  const worldForce = transformDirection(vehicle.attitude, localForce);
  worldForce.y -= vehicle.spec.mass * 9.81;
  const acceleration = mulVec3(worldForce, 1 / vehicle.spec.mass);
  vehicle.linearVelocity = addVec3(vehicle.linearVelocity, mulVec3(acceleration, dt));

  const maxSpeed = spec.maxSpeed + vehicle.boost * 35;
  const newSpeed = lengthVec3(vehicle.linearVelocity);
  if (newSpeed > maxSpeed) {
    vehicle.linearVelocity = mulVec3(normalizeVec3(vehicle.linearVelocity), maxSpeed);
  }

  const wasGrounded = vehicle.grounded;
  const sinkRate = -vehicle.linearVelocity.y;

  const ground = world.sampleGround(vehicle.position);
  let nextPosition = addVec3(vehicle.position, mulVec3(vehicle.linearVelocity, dt));
  nextPosition = resolveObstacleCollision(vehicle, nextPosition, 3.5, world);
  if (ground.hit && nextPosition.y <= ground.height + 6) {
    nextPosition.y = ground.height + 6;

    if (!wasGrounded) {
      const groundSpeed = Math.hypot(vehicle.linearVelocity.x, vehicle.linearVelocity.z);
      const bankDeg = Math.abs(angle16ToSignedDeg(vehicle.attitude.b));
      const pitchDeg = angle16ToSignedDeg(vehicle.attitude.p);
      const onRunway = world.isOnRunway(nextPosition);
      const result = classifyTouchdown({ sinkRate, groundSpeed, bankDeg, pitchDeg, onRunway });
      if (result === "crashed") {
        vehicle.condition = "crashed";
        vehicle.linearVelocity = { x: 0, y: 0, z: 0 };
        vehicle.angularVelocity = { x: 0, y: 0, z: 0 };
      }
    }

    vehicle.linearVelocity.y = Math.max(0, vehicle.linearVelocity.y);
    vehicle.grounded = true;
  } else {
    vehicle.grounded = false;
  }

  vehicle.position = nextPosition;
  vehicle.engineRpm = 1400 + Math.max(0, forwardSpeed) * 55;
  vehicle.aoaDeg = aoaDeg;
  vehicle.stall = stall;
}
