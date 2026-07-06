import { GameRuntime, type GameRuntimeOptions, type SimActor } from "../game-runtime";

export type { GameRuntime, SimActor };

export interface SimulationRuntime {
  start(): void;
}

// Phase 0 adapter: gameplay modes boot through a simulator entrypoint while the
// existing GameRuntime continues to own behavior. Later phases will replace
// this adapter with subsystem-driven simulation modules under src/sim/.
export function createSimulationRuntime(options: GameRuntimeOptions): SimulationRuntime {
  return new GameRuntime(options);
}
