import type { Attitude, CameraMode, CameraPose, PosAtt, VehicleSpec, Vec3 } from "../types";
import { clampCameraPitch, wrapAngle16 } from "../input";
import { convLtoG, makeTrigonomy, rotFastLtoG, vec3, vectorToHeadPitch } from "../math";
import { WorldQueryService } from "../world-query";

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

function addVec3(a: Vec3, b: Vec3): Vec3 {
  return { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z };
}

function subVec3(a: Vec3, b: Vec3): Vec3 {
  return { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z };
}

function mulVec3(value: Vec3, scalar: number): Vec3 {
  return { x: value.x * scalar, y: value.y * scalar, z: value.z * scalar };
}

function lengthVec3(value: Vec3): number {
  return Math.hypot(value.x, value.y, value.z);
}

function normalizeVec3(value: Vec3): Vec3 {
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

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function lerpVec3(a: Vec3, b: Vec3, t: number): Vec3 {
  return {
    x: lerp(a.x, b.x, t),
    y: lerp(a.y, b.y, t),
    z: lerp(a.z, b.z, t),
  };
}

function basisFromAttitude(attitude: Attitude): { forward: Vec3; right: Vec3; up: Vec3 } {
  const trig = makeTrigonomy(attitude);
  const forward = vec3(0, 0, 0);
  const right = vec3(0, 0, 0);
  const up = vec3(0, 0, 0);
  rotFastLtoG(forward, vec3(0, 0, 1), trig);
  rotFastLtoG(right, vec3(1, 0, 0), trig);
  rotFastLtoG(up, vec3(0, 1, 0), trig);
  return { forward, right, up };
}

export interface CameraTrimState {
  heading: number;
  pitch: number;
  zoom: number;
}

export interface CameraUpdateInput {
  cameraMode: CameraMode;
  cameraPose: CameraPose;
  vehiclePose: PosAtt;
  vehicleVelocity: Vec3;
  vehicleSpec: VehicleSpec;
  debugTrim: CameraTrimState;
  worldQuery: WorldQueryService;
  dt: number;
}

export function updateVehicleCamera(input: CameraUpdateInput): CameraPose {
  const {
    cameraMode,
    cameraPose,
    vehiclePose,
    vehicleVelocity,
    vehicleSpec,
    debugTrim,
    worldQuery,
    dt,
  } = input;
  const vehicleBasis = basisFromAttitude(vehiclePose.a);
  const velocityLead = mulVec3(vehicleVelocity, 0.08);
  const target = addVec3(
    vehiclePose.p,
    addVec3(
      mulVec3(vehicleBasis.up, vehicleSpec.camera.chaseHeight * 0.3),
      mulVec3(vehicleBasis.forward, vehicleSpec.camera.chaseLead)
    )
  );

  let desiredPosition = { ...cameraPose.posAtt.p };
  if (cameraMode === "cockpit") {
    desiredPosition = vec3(0, 0, 0);
    convLtoG(desiredPosition, vehicleSpec.camera.cockpitOffset, {
      p: vehiclePose.p,
      a: vehiclePose.a,
      t: makeTrigonomy(vehiclePose.a),
    });
  } else if (cameraMode === "orbit") {
    const orbitHeading = (debugTrim.heading / 0x10000) * Math.PI * 2;
    const orbitPitch = clamp((debugTrim.pitch / 0x10000) * 360, -80, 80) * (Math.PI / 180);
    const orbitDistance = vehicleSpec.camera.orbitDistance / debugTrim.zoom;
    desiredPosition = {
      x: target.x + Math.sin(orbitHeading) * Math.cos(orbitPitch) * orbitDistance,
      y: target.y + Math.sin(orbitPitch) * orbitDistance + 2.5,
      z: target.z - Math.cos(orbitHeading) * Math.cos(orbitPitch) * orbitDistance,
    };
  } else {
    const chaseDistance = vehicleSpec.camera.chaseDistance / debugTrim.zoom;
    const chaseOffset = addVec3(
      mulVec3(vehicleBasis.forward, -chaseDistance),
      addVec3(mulVec3(vehicleBasis.up, vehicleSpec.camera.chaseHeight), velocityLead)
    );
    desiredPosition = addVec3(vehiclePose.p, chaseOffset);
  }

  if (cameraMode !== "cockpit") {
    const resolvedDistance = worldQuery.resolveCameraDistance(target, desiredPosition);
    const desiredDirection = normalizeVec3(subVec3(desiredPosition, target));
    desiredPosition = addVec3(target, mulVec3(desiredDirection, resolvedDistance));
    desiredPosition = worldQuery.constrainPointAboveGround(
      desiredPosition,
      vehicleSpec.kind === "car" ? 1.4 : 3.2
    );
  }

  const nextPose: CameraPose = {
    posAtt: {
      p: lerpVec3(
        cameraPose.posAtt.p,
        desiredPosition,
        clamp(1 - Math.exp(-vehicleSpec.camera.damping * dt), 0, 1)
      ),
      a: { ...cameraPose.posAtt.a },
    },
    target,
    distance: cameraPose.distance,
    zoom: debugTrim.zoom,
  };

  const lookVector = subVec3(target, nextPose.posAtt.p);
  vectorToHeadPitch(nextPose.posAtt.a, lookVector);
  if (cameraMode === "chase") {
    nextPose.posAtt.a.h = wrapAngle16(nextPose.posAtt.a.h + debugTrim.heading);
    nextPose.posAtt.a.p = clampCameraPitch(nextPose.posAtt.a.p + debugTrim.pitch);
  } else if (cameraMode === "cockpit") {
    nextPose.posAtt.a = { ...vehiclePose.a };
    nextPose.posAtt.a.h = wrapAngle16(nextPose.posAtt.a.h + debugTrim.heading);
    nextPose.posAtt.a.p = clampCameraPitch(nextPose.posAtt.a.p + debugTrim.pitch);
  }
  nextPose.distance = lengthVec3(subVec3(nextPose.posAtt.p, target));
  return nextPose;
}
