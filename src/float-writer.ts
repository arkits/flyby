// Growable Float32 staging buffer reused across frames to avoid per-frame
// number[] + Float32Array allocation on the smoke/vapor hot path.
export class FloatWriter {
  private data: Float32Array;
  private count = 0;

  constructor(initialCapacity = 1024) {
    this.data = new Float32Array(Math.max(1, initialCapacity));
  }

  get length(): number {
    return this.count;
  }

  push(...values: number[]): void {
    const needed = this.count + values.length;
    if (needed > this.data.length) {
      let capacity = this.data.length * 2;
      while (capacity < needed) capacity *= 2;
      const next = new Float32Array(capacity);
      next.set(this.data.subarray(0, this.count));
      this.data = next;
    }
    for (const value of values) this.data[this.count++] = value;
  }

  view(): Float32Array {
    return this.data.subarray(0, this.count);
  }

  reset(): void {
    this.count = 0;
  }
}
