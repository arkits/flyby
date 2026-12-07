import type { PosAtt } from "../types";

export interface ReplayFrame {
  time: number;
  actors: Array<{ key: string; transform: PosAtt }>;
}

export interface ReplayEvent {
  time: number;
  type: "takeoff" | "landing" | "crash" | "smoke" | "score";
  value?: number;
}

export class ReplayRecorder {
  readonly frames: ReplayFrame[] = [];
  readonly events: ReplayEvent[] = [];
  private readonly maxFrames: number;

  constructor(maxFrames = 7200) {
    this.maxFrames = maxFrames;
  }

  recordFrame(frame: ReplayFrame): void {
    this.frames.push(frame);
    if (this.frames.length > this.maxFrames) this.frames.shift();
  }

  recordEvent(event: ReplayEvent): void {
    this.events.push(event);
  }

  clear(): void {
    this.frames.length = 0;
    this.events.length = 0;
  }
}
