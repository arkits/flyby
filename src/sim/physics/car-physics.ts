// Pure car physics step, extracted verbatim from GameRuntime.stepCar (Task 6).

import type { VehicleCommand, VehicleState } from "../../types";
import { cos16, convLtoG, makeTrigonomy, sin16, vec3 } from "../../math";
import { wrapAngle16 } from "../../input";
import {
  addVec3,
  clamp,
  degreesToAngle16,
  dotVec3,
  expDamp,
  flattenXZ,
  lengthVec3,
  lerpAngle16,
  mulVec3,
  resolveObstacleCollision,
  type PhysicsWorld,
} from "./physics-math";

export type { PhysicsWorld } from "./physics-math";

export function stepCarPhysics(
  vehicle: VehicleState,
  command: VehicleCommand,
  dt: number,
  world: PhysicsWorld
): void {
  const spec = vehicle.spec.car;
  if (!spec) return;

  vehicle.throttle = command.throttle;
  vehicle.brake = command.brake;
  vehicle.steer = command.steer;
  vehicle.boost = command.handbrake;

  const forwardFlat = {
    x: -sin16(vehicle.attitude.h),
    y: 0,
    z: cos16(vehicle.attitude.h),
  };
  const rightFlat = {
    x: forwardFlat.z,
    y: 0,
    z: -forwardFlat.x,
  };

  const forwardSpeed = dotVec3(vehicle.linearVelocity, forwardFlat);
  const lateralSpeed = dotVec3(vehicle.linearVelocity, rightFlat);
  let driveForce = command.throttle * spec.engineForce;
  if (command.brake > 0.05) {
    if (Math.abs(forwardSpeed) < 2 && command.throttle < 0.1) {
      driveForce -= command.brake * spec.reverseForce;
    } else {
      driveForce -= Math.sign(forwardSpeed || 1) * spec.brakeForce * command.brake;
    }
  }
  if (command.handbrake > 0.05) {
    driveForce -= Math.sign(forwardSpeed || 1) * spec.handbrakeForce * command.handbrake * 0.4;
  }

  const dragForward = -forwardSpeed * 1.9;
  const dragLateral = -lateralSpeed * spec.lateralGrip * (command.handbrake > 0.05 ? 0.24 : 1);
  const forwardAccel = driveForce / vehicle.spec.mass + dragForward;
  const lateralAccel = dragLateral;
  let newVelocity = addVec3(
    vehicle.linearVelocity,
    addVec3(mulVec3(forwardFlat, forwardAccel * dt), mulVec3(rightFlat, lateralAccel * dt))
  );

  const flatSpeed = lengthVec3({ x: newVelocity.x, y: 0, z: newVelocity.z });
  if (flatSpeed > spec.maxSpeed) {
    const flat = flattenXZ(newVelocity);
    newVelocity = {
      x: flat.x * spec.maxSpeed,
      y: newVelocity.y,
      z: flat.z * spec.maxSpeed,
    };
  }

  const steerAuthority = clamp(flatSpeed / 16, 0.15, 1);
  const yawRateTarget =
    command.steer * spec.steerAngleDeg * steerAuthority * (1 + command.handbrake * 0.35) * 3.2;
  vehicle.angularVelocity.x = expDamp(vehicle.angularVelocity.x, yawRateTarget, 7, dt);
  vehicle.attitude.h = wrapAngle16(
    vehicle.attitude.h + degreesToAngle16(vehicle.angularVelocity.x * dt)
  );

  const wheelHeights: number[] = [];
  let compressionTotal = 0;
  let groundedCount = 0;
  const trig = makeTrigonomy(vehicle.attitude);
  spec.wheels.forEach((wheel, index) => {
    const mount = vec3(0, 0, 0);
    convLtoG(mount, wheel.localPosition, {
      p: vehicle.position,
      a: vehicle.attitude,
      t: trig,
    });
    const sample = world.sampleGround(mount);
    const wheelBottom = mount.y - (wheel.radius + wheel.suspensionRestLength);
    const compression = sample.hit
      ? clamp((sample.height - wheelBottom) / wheel.suspensionRestLength, 0, 1)
      : 0;
    vehicle.wheelCompression[index] = compression;
    vehicle.wheelGrounded[index] = sample.hit && compression > 0;
    compressionTotal += compression;
    if (sample.hit) {
      wheelHeights.push(sample.height + wheel.radius);
    }
    if (vehicle.wheelGrounded[index]) {
      groundedCount += 1;
    }
  });

  const avgWheelHeight =
    wheelHeights.length > 0
      ? wheelHeights.reduce((sum, value) => sum + value, 0) / wheelHeights.length
      : vehicle.position.y - spec.rideHeight;
  const avgCompression = spec.wheels.length > 0 ? compressionTotal / spec.wheels.length : 0;

  let nextPosition = addVec3(vehicle.position, mulVec3(newVelocity, dt));
  nextPosition = resolveObstacleCollision(vehicle, nextPosition, 1.5, world);
  nextPosition.y = avgWheelHeight + spec.rideHeight + avgCompression * 0.12;
  nextPosition = world.constrainPointAboveGround(nextPosition, spec.rideHeight);
  vehicle.position = nextPosition;
  vehicle.linearVelocity = {
    x: newVelocity.x,
    y: 0,
    z: newVelocity.z,
  };
  vehicle.grounded = groundedCount > 0;

  const frontAverage =
    ((vehicle.wheelCompression[0] ?? 0) + (vehicle.wheelCompression[1] ?? 0)) * 0.5;
  const rearAverage =
    ((vehicle.wheelCompression[2] ?? 0) + (vehicle.wheelCompression[3] ?? 0)) * 0.5;
  const leftAverage =
    ((vehicle.wheelCompression[0] ?? 0) + (vehicle.wheelCompression[2] ?? 0)) * 0.5;
  const rightAverage =
    ((vehicle.wheelCompression[1] ?? 0) + (vehicle.wheelCompression[3] ?? 0)) * 0.5;
  const targetPitch = degreesToAngle16((rearAverage - frontAverage) * 9);
  const targetBank = degreesToAngle16(
    (leftAverage - rightAverage) * 12 - command.steer * flatSpeed * 0.8
  );
  vehicle.attitude.p = lerpAngle16(vehicle.attitude.p, targetPitch, clamp(dt * 5, 0, 1));
  vehicle.attitude.b = lerpAngle16(vehicle.attitude.b, targetBank, clamp(dt * 6, 0, 1));
  vehicle.engineRpm = 1200 + Math.max(0, Math.abs(forwardSpeed)) * 110;
  vehicle.aoaDeg = 0;
  vehicle.stall = 0;
}
