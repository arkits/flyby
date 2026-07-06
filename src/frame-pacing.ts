// FLYBY.C accepts one PassedTime() slice (>= 0.02s) at a time and draws after
// each accepted slice. planFrameSteps maps accumulated browser time onto that
// cadence, with a cap so a stalled tab does not spiral.
export function planFrameSteps(
  accumulator: number,
  step: number,
  maxStepsPerFrame: number
): { steps: number; remainder: number; overloaded: boolean } {
  const wanted = Math.floor(accumulator / step);
  const steps = Math.min(wanted, maxStepsPerFrame);
  const overloaded = wanted > maxStepsPerFrame;
  const remainder = overloaded ? accumulator % step : accumulator - steps * step;
  return { steps, remainder, overloaded };
}
