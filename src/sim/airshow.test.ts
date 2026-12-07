import { expect, test } from "vitest";
import { buildAirshowScore } from "./airshow";

test("buildAirshowScore combines landing and capped rotation scores", () => {
  const landing: any = { score: 80 };
  expect(buildAirshowScore(landing, 720)).toEqual({ landing: 80, aerobatic: 100, total: 180 });
});
