import type { CameraMode, RunwayApproachState, SimulatorSpawnMode, VehicleState } from "../types";
import type { ScenarioSnapshot } from "./scenario-system";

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
  scenario?: ScenarioSnapshot;
}

export interface GameHudStrings {
  title: string;
  badge: string;
  speed: string;
  rpm: string;
  state: string;
  camera: string;
  primary: string;
  secondary: string;
  runway: string;
}

export function buildGameHudStrings(model: GameHudModel): GameHudStrings {
  const { vehicle, cameraMode, paused, spawnMode, aircraftName, cameraDistance, runwayState } =
    model;
  const primary =
    vehicle.spec.kind === "aircraft"
      ? `alt ${vehicle.position.y.toFixed(1)} m | spawn ${spawnMode}`
      : `steer ${(vehicle.steer * 100).toFixed(0)}% | spawn ${spawnMode}`;
  const aircraftConfiguration = vehicle.configuration
    ? ` | gear ${vehicle.configuration.gearDown ? "down" : "up"} | flaps ${vehicle.configuration.flaps} | smoke ${vehicle.configuration.smokeEnabled ? "on" : "off"}`
    : "";
  const secondary =
    vehicle.spec.kind === "aircraft"
      ? `aoa ${vehicle.aoaDeg.toFixed(1)} deg | stall ${(vehicle.stall * 100).toFixed(0)}%${aircraftConfiguration}`
      : `susp ${vehicle.wheelCompression.map((value) => value.toFixed(2)).join(" / ")}`;
  const runwayLine = runwayState.runway
    ? `rw ${runwayState.runway.key} | ctr ${runwayState.lateralOffset.toFixed(1)} m | thr ${runwayState.distanceToThreshold.toFixed(0)} m | hdg ${runwayState.headingErrorDeg.toFixed(1)} deg`
    : "rw off-field";

  return {
    title: aircraftName,
    badge: cameraMode,
    speed: `${speedString(vehicle)} m/s`,
    rpm: vehicle.engineRpm.toFixed(0),
    state:
      vehicle.condition === "crashed"
        ? "crashed — press R"
        : paused
          ? "paused"
          : (model.scenario?.phase ?? "live"),
    camera: `${cameraDistance.toFixed(1)} m`,
    primary,
    secondary,
    runway: model.scenario?.landing
      ? `${runwayLine} | landing ${model.scenario.landing.grade} ${model.scenario.landing.score}`
      : runwayLine,
  };
}

export class GameHudView {
  private readonly els: Record<keyof GameHudStrings, HTMLElement>;
  private last: Partial<GameHudStrings> = {};

  constructor(root: HTMLElement) {
    root.innerHTML = `
      <div class="game-console__header">
        <span class="game-console__title" data-hud="title"></span>
        <span class="game-console__badge" data-hud="badge"></span>
      </div>
      <div class="game-console__grid">
        <div><span>speed</span><strong data-hud="speed"></strong></div>
        <div><span>rpm</span><strong data-hud="rpm"></strong></div>
        <div><span>state</span><strong data-hud="state"></strong></div>
        <div><span>camera</span><strong data-hud="camera"></strong></div>
      </div>
      <div class="game-console__line" data-hud="primary"></div>
      <div class="game-console__line" data-hud="secondary"></div>
      <div class="game-console__line" data-hud="runway"></div>
    `;
    const pick = (key: string) => root.querySelector<HTMLElement>(`[data-hud="${key}"]`)!;
    this.els = {
      title: pick("title"),
      badge: pick("badge"),
      speed: pick("speed"),
      rpm: pick("rpm"),
      state: pick("state"),
      camera: pick("camera"),
      primary: pick("primary"),
      secondary: pick("secondary"),
      runway: pick("runway"),
    };
  }

  update(model: GameHudModel): void {
    const next = buildGameHudStrings(model);
    for (const key of Object.keys(next) as Array<keyof GameHudStrings>) {
      if (this.last[key] !== next[key]) {
        this.els[key].textContent = next[key];
        this.last[key] = next[key];
      }
    }
  }
}
