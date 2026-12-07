import type { Vec3 } from "../types";

export interface TargetDescriptor {
  key: string;
  position: Vec3;
  faction: string;
  health: number;
}

export interface HardpointDescriptor {
  key: string;
  localPosition: Vec3;
  payload: string | null;
}

export interface DamageEvent {
  sourceKey: string;
  targetKey: string;
  amount: number;
}

export interface MissionTrigger {
  key: string;
  condition: "enter-region" | "target-destroyed" | "time-elapsed";
  value: string | number;
}

export interface CombatHooks {
  targets: readonly TargetDescriptor[];
  hardpoints: readonly HardpointDescriptor[];
  applyDamage(event: DamageEvent): void;
  evaluateTriggers(elapsedTime: number): readonly MissionTrigger[];
}
