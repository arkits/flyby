// Touchdown classification for the aircraft ground-contact transition.
// See spec/11 for the simcade crash rules this codifies.

export interface TouchdownInput {
  sinkRate: number; // m/s downward, positive = descending
  groundSpeed: number; // m/s
  bankDeg: number; // absolute bank at contact
  pitchDeg: number; // signed pitch at contact
  onRunway: boolean;
}

export type TouchdownResult = "landed" | "crashed";

export function classifyTouchdown(input: TouchdownInput): TouchdownResult {
  if (input.sinkRate > 8) return "crashed";
  if (input.bankDeg > 25) return "crashed";
  if (input.pitchDeg < -12) return "crashed";
  if (!input.onRunway && input.groundSpeed > 30) return "crashed";
  return "landed";
}
