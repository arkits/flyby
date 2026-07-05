import type { CameraMode, RunwayApproachState, SimulatorSpawnMode, VehicleState } from "../types";

function speedString(vehicle: VehicleState): string {
  return Math.hypot(
    vehicle.linearVelocity.x,
    vehicle.linearVelocity.y,
    vehicle.linearVelocity.z
  ).toFixed(1);
}

export interface GameHudModel {
  vehicle: VehicleState;
  cameraMode: CameraMode;
  paused: boolean;
  spawnMode: SimulatorSpawnMode;
  aircraftName: string;
  cameraDistance: number;
  runwayState: RunwayApproachState;
}

export function buildGameHudMarkup(model: GameHudModel): string {
  const { vehicle, cameraMode, paused, spawnMode, aircraftName, cameraDistance, runwayState } =
    model;
  const primary =
    vehicle.spec.kind === "aircraft"
      ? `alt ${vehicle.position.y.toFixed(1)} m | spawn ${spawnMode}`
      : `steer ${(vehicle.steer * 100).toFixed(0)}% | spawn ${spawnMode}`;
  const secondary =
    vehicle.spec.kind === "aircraft"
      ? `aoa ${vehicle.aoaDeg.toFixed(1)} deg | stall ${(vehicle.stall * 100).toFixed(0)}%`
      : `susp ${vehicle.wheelCompression.map((value) => value.toFixed(2)).join(" / ")}`;
  const runwayLine = runwayState.runway
    ? `rw ${runwayState.runway.key} | ctr ${runwayState.lateralOffset.toFixed(1)} m | thr ${runwayState.distanceToThreshold.toFixed(0)} m | hdg ${runwayState.headingErrorDeg.toFixed(1)} deg`
    : "rw off-field";

  return `
    <div class="game-console__header">
      <span class="game-console__title">${aircraftName}</span>
      <span class="game-console__badge">${cameraMode}</span>
    </div>
    <div class="game-console__grid">
      <div><span>speed</span><strong>${speedString(vehicle)} m/s</strong></div>
      <div><span>rpm</span><strong>${vehicle.engineRpm.toFixed(0)}</strong></div>
      <div><span>state</span><strong>${paused ? "paused" : "live"}</strong></div>
      <div><span>camera</span><strong>${cameraDistance.toFixed(1)} m</strong></div>
    </div>
    <div class="game-console__line">${primary}</div>
    <div class="game-console__line">${secondary}</div>
    <div class="game-console__line">${runwayLine}</div>
  `;
}
