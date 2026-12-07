import type { LandingQuality } from "../types";

export interface AirshowScore {
  landing: number;
  aerobatic: number;
  total: number;
}

export function buildAirshowScore(
  landing: LandingQuality | null,
  rotationDegrees: number
): AirshowScore {
  const landingScore = landing?.score ?? 0;
  const aerobatic = Math.max(0, Math.min(100, Math.round(Math.abs(rotationDegrees) / 3.6)));
  return { landing: landingScore, aerobatic, total: landingScore + aerobatic };
}
