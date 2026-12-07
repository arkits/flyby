import type {
  LandingQuality,
  RunwayApproachState,
  SimulatorScenarioPhase,
  VehicleState,
} from "../types";

export interface ScenarioSnapshot {
  phase: SimulatorScenarioPhase;
  completed: boolean;
  landing: LandingQuality | null;
}

export function scoreLanding(
  sinkRate: number,
  runway: RunwayApproachState,
  crashed: boolean
): LandingQuality {
  const lateral = Number.isFinite(runway.lateralOffset) ? Math.abs(runway.lateralOffset) : 100;
  const heading = Number.isFinite(runway.headingErrorDeg) ? Math.abs(runway.headingErrorDeg) : 180;
  const score = crashed
    ? 0
    : Math.max(0, Math.round(100 - sinkRate * 7 - lateral * 1.5 - heading * 1.2));
  const grade = crashed ? "crash" : score >= 90 ? "perfect" : score >= 65 ? "good" : "rough";
  return { sinkRate, lateralOffset: lateral, headingErrorDeg: heading, score, grade };
}

export class ScenarioSystem {
  private phase: SimulatorScenarioPhase = "ready";
  private landing: LandingQuality | null = null;

  update(
    previous: Pick<VehicleState, "grounded" | "linearVelocity">,
    vehicle: VehicleState,
    runway: RunwayApproachState
  ): ScenarioSnapshot {
    if (vehicle.condition === "crashed") {
      this.phase = "crashed";
      if (!this.landing) {
        this.landing = scoreLanding(Math.max(0, -previous.linearVelocity.y), runway, true);
      }
    } else if (previous.grounded && !vehicle.grounded) {
      this.phase = "airborne";
    } else if (!previous.grounded && vehicle.grounded) {
      this.phase = "landed";
      this.landing = scoreLanding(Math.max(0, -previous.linearVelocity.y), runway, false);
    } else if (!vehicle.grounded && runway.runway && runway.distanceToThreshold < 1200) {
      this.phase = "approach";
    } else if (
      vehicle.grounded &&
      Math.hypot(vehicle.linearVelocity.x, vehicle.linearVelocity.z) > 5
    ) {
      this.phase = "takeoff";
    }
    return this.snapshot();
  }

  reset(): void {
    this.phase = "ready";
    this.landing = null;
  }

  snapshot(): ScenarioSnapshot {
    return { phase: this.phase, completed: this.phase === "landed", landing: this.landing };
  }
}
