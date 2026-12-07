import { expect, test } from "vitest";
import { ReplayRecorder } from "./replay";

test("ReplayRecorder bounds frames and retains events", () => {
  const recorder = new ReplayRecorder(2);
  const actors: any[] = [];
  recorder.recordFrame({ time: 1, actors });
  recorder.recordFrame({ time: 2, actors });
  recorder.recordFrame({ time: 3, actors });
  recorder.recordEvent({ time: 3, type: "landing", value: 90 });
  expect(recorder.frames.map((frame) => frame.time)).toEqual([2, 3]);
  expect(recorder.events).toHaveLength(1);
});
