import type { AppMode, GpuSrf, SrfModel, VehicleSpec } from "../types";

export interface ModelAsset {
  model: SrfModel;
  gpu: GpuSrf;
}

const F16_SPEC: VehicleSpec = {
  key: "freeflight-f16",
  label: "F-16 Free Flight",
  kind: "aircraft",
  modelFile: "f16.srf",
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

const F18_SPEC: VehicleSpec = {
  ...F16_SPEC,
  key: "freeflight-f18",
  label: "F-18 Free Flight",
  modelFile: "f18.srf",
  mass: 14500,
  inertia: { x: 5600, y: 4200, z: 5900 },
  aircraft: {
    ...F16_SPEC.aircraft!,
    cruiseSpeed: 104,
    maxSpeed: 220,
    thrust: 162000,
    liftPower: 13,
    pitchRate: 62,
    rollRate: 108,
    yawRate: 32,
  },
};

const SU27_SPEC: VehicleSpec = {
  ...F16_SPEC,
  key: "freeflight-su27",
  label: "Su-27 Free Flight",
  modelFile: "su27.srf",
  mass: 16800,
  inertia: { x: 6300, y: 4700, z: 6900 },
  aircraft: {
    ...F16_SPEC.aircraft!,
    cruiseSpeed: 116,
    maxSpeed: 245,
    thrust: 178000,
    liftPower: 13.4,
    drag: 0.05,
    pitchRate: 64,
    rollRate: 102,
    yawRate: 30,
  },
};

const CAR_SPEC: VehicleSpec = {
  key: "formula-car",
  label: "F1 Drive",
  kind: "car",
  modelFile: "f1.srf",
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

export function pickVehicleSpec(mode: Exclude<AppMode, "scriptedFlyby">): VehicleSpec {
  return mode === "drive" ? CAR_SPEC : F16_SPEC;
}

function titleCaseAircraftLabel(file: string): string {
  return file.replace(/\.srf$/i, "").toUpperCase();
}

export function resolveVehicleSpec(
  mode: Exclude<AppMode, "scriptedFlyby">,
  selectedAircraftFile: string | null
): VehicleSpec {
  if (mode === "drive") {
    return CAR_SPEC;
  }
  switch (selectedAircraftFile?.toLowerCase()) {
    case "f18.srf":
      return F18_SPEC;
    case "su27.srf":
      return SU27_SPEC;
    case "f16.srf":
    case null:
      return F16_SPEC;
    default:
      if (selectedAircraftFile === null) {
        return F16_SPEC;
      }
      return {
        ...F16_SPEC,
        key: `freeflight-${selectedAircraftFile.replace(/\.srf$/i, "").toLowerCase()}`,
        label: `${titleCaseAircraftLabel(selectedAircraftFile)} Free Flight`,
        modelFile: selectedAircraftFile,
      };
  }
}

export function fallbackAsset(
  spec: VehicleSpec,
  modelsByFile: Map<string, ModelAsset>
): ModelAsset {
  const direct = modelsByFile.get(spec.modelFile);
  if (direct) return direct;
  const first = modelsByFile.values().next().value as ModelAsset | undefined;
  if (!first) {
    throw new Error("No vehicle models were loaded for gameplay modes");
  }
  return first;
}
