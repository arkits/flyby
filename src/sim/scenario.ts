import type { SimulatorSpawnMode, VehicleSpec, VehicleState } from "../types";
import { WorldQueryService } from "../world-query";

export interface VehicleSpawnOptions {
  spec: VehicleSpec;
  initialAltitude: number;
  spawnMode: SimulatorSpawnMode;
  worldQuery: WorldQueryService;
}

export function createInitialVehicleState(options: VehicleSpawnOptions): VehicleState {
  const { spec, initialAltitude, spawnMode, worldQuery } = options;
  if (spec.kind === "aircraft") {
    const runway = worldQuery.runways[0] ?? null;
    const cruiseSpeed = spec.aircraft?.cruiseSpeed ?? 100;
    if (spawnMode === "runway" && runway) {
      const spawn = worldQuery.fitPointToGround(
        {
          x: runway.start.x + (runway.end.x - runway.start.x) * 0.1,
          y: 0,
          z: runway.start.z + (runway.end.z - runway.start.z) * 0.1,
        },
        6
      );
      return {
        spec,
        position: spawn,
        attitude: { h: runway.heading, p: 0, b: 0 },
        linearVelocity: { x: 0, y: 0, z: 0 },
        angularVelocity: { x: 0, y: 0, z: 0 },
        grounded: true,
        throttle: 0,
        brake: 0,
        steer: 0,
        boost: 0,
        engineRpm: 1800,
        gear: 1,
        stall: 0,
        aoaDeg: 0,
        wheelCompression: [],
        wheelGrounded: [],
        condition: "ok",
      };
    }

    if (spawnMode === "approach" && runway) {
      const dx = runway.end.x - runway.start.x;
      const dz = runway.end.z - runway.start.z;
      const runwayLength = Math.hypot(dx, dz) || 1;
      const forward = { x: dx / runwayLength, y: 0, z: dz / runwayLength };
      const threshold = runway.start;
      return {
        spec,
        position: {
          x: threshold.x - forward.x * 900,
          y: Math.max(initialAltitude + 20, 120),
          z: threshold.z - forward.z * 900,
        },
        attitude: { h: runway.heading, p: -900, b: 0 },
        linearVelocity: { x: forward.x * cruiseSpeed, y: -4, z: forward.z * cruiseSpeed },
        angularVelocity: { x: 0, y: 0, z: 0 },
        grounded: false,
        throttle: 0.58,
        brake: 0,
        steer: 0,
        boost: 0,
        engineRpm: 4200,
        gear: 1,
        stall: 0,
        aoaDeg: 0,
        wheelCompression: [],
        wheelGrounded: [],
        condition: "ok",
      };
    }

    return {
      spec,
      position: { x: 92.86, y: Math.max(initialAltitude + 55, 170), z: -420 },
      attitude: { h: 0, p: 0, b: 0 },
      linearVelocity: { x: 0, y: 0, z: cruiseSpeed },
      angularVelocity: { x: 0, y: 0, z: 0 },
      grounded: false,
      throttle: 0.72,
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

  const rideHeight = spec.car?.rideHeight ?? 0.6;
  const runway = worldQuery.runways[0] ?? null;
  const spawnPoint = runway ? runway.center : { x: 92.86, y: 0, z: 19.84 };
  const spawn = worldQuery.fitPointToGround({ x: spawnPoint.x, y: 0, z: spawnPoint.z }, rideHeight);
  return {
    spec,
    position: spawn,
    attitude: { h: runway?.heading ?? 0, p: 0, b: 0 },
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
    wheelCompression: Array.from({ length: spec.car?.wheels.length ?? 0 }, () => 0),
    wheelGrounded: Array.from({ length: spec.car?.wheels.length ?? 0 }, () => true),
    condition: "ok",
  };
}
