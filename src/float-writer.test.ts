import { describe, expect, it } from "vitest";
import { FloatWriter } from "./float-writer";

describe("FloatWriter", () => {
  it("accumulates values and exposes an exact-length view", () => {
    const w = new FloatWriter(4);
    w.push(1, 2, 3);
    w.push(4, 5);
    expect(w.length).toBe(5);
    expect(Array.from(w.view())).toEqual([1, 2, 3, 4, 5]);
  });

  it("grows past its initial capacity", () => {
    const w = new FloatWriter(2);
    for (let i = 0; i < 100; i++) w.push(i);
    expect(w.length).toBe(100);
    expect(w.view()[99]).toBe(99);
  });

  it("reset reuses the buffer without reallocating", () => {
    const w = new FloatWriter(8);
    w.push(1, 2, 3);
    const before = w.view().buffer;
    w.reset();
    expect(w.length).toBe(0);
    w.push(9);
    expect(w.view().buffer).toBe(before);
    expect(Array.from(w.view())).toEqual([9]);
  });
});
