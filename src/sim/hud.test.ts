import { describe, expect, it } from "vitest";
import { buildGameHudStrings, type GameHudModel } from "./hud";

function model(): GameHudModel {
  return {
    vehicle: {
      spec: { kind: "aircraft" },
      position: { x: 0, y: 152.34, z: 0 },
      linearVelocity: { x: 3, y: 4, z: 0 },
      engineRpm: 1834.6,
      aoaDeg: 4.26,
      stall: 0.125,
      steer: 0,
      wheelCompression: [0, 0, 0, 0],
      condition: "ok",
    } as GameHudModel["vehicle"],
    cameraMode: "chase",
    paused: false,
    spawnMode: "runway",
    aircraftName: "Test Craft",
    cameraDistance: 42.5,
    runwayState: { runway: null, lateralOffset: 0, distanceToThreshold: 0, headingErrorDeg: 0 },
  };
}

describe("buildGameHudStrings", () => {
  it("formats aircraft telemetry", () => {
    const s = buildGameHudStrings(model());
    expect(s.speed).toBe("5.0 m/s");
    expect(s.rpm).toBe("1835");
    expect(s.state).toBe("live");
    expect(s.primary).toBe("alt 152.3 m | spawn runway");
    expect(s.secondary).toBe("aoa 4.3 deg | stall 13%");
    expect(s.runway).toBe("rw off-field");
  });

  it("shows the crashed state and reset hint when the vehicle has crashed", () => {
    const m = model();
    m.vehicle.condition = "crashed";
    const s = buildGameHudStrings(m);
    expect(s.state).toBe("crashed — press R");
  });
});
