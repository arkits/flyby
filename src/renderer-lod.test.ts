import { describe, expect, it } from "vitest";
import { partitionFieldForLod } from "./renderer";
import type { Field, SrfModel } from "./types";

function emptyField(): Field {
  return { srf: [], ter: [], plt: [], pc2: [], fld: [], rgn: [] } as unknown as Field;
}

function emptySrfModel(): SrfModel {
  return { bbox: [], nv: 0, vertices: [], np: 0, polygons: [] };
}

describe("partitionFieldForLod", () => {
  it("keeps unlimited objects in base and splits LOD objects into chunks", () => {
    const field = emptyField();
    const posAt = (x: number) => ({ p: { x, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } });
    field.srf.push(
      { fn: "a.srf", id: 1, tag: "a", pos: posAt(0), lodDist: 10000000, srf: emptySrfModel() },
      { fn: "b.srf", id: 2, tag: "b", pos: posAt(500), lodDist: 3000, srf: emptySrfModel() }
    );
    const { base, lodChunks } = partitionFieldForLod(field);
    expect(base.srf.map((s) => s.id)).toEqual([1]);
    expect(lodChunks).toHaveLength(1);
    expect(lodChunks[0].lodDist).toBe(3000);
    expect(lodChunks[0].center.x).toBe(500);
    expect(lodChunks[0].field.srf[0].id).toBe(2);
  });

  it("treats lodDist=0 as LOD-limited (visible only at distance 0), not unlimited", () => {
    // Matches BiCheckLod/isWithinLod semantics: lodDist=0 means "never visible"
    // (except exactly at the object's own position), so it must become its own
    // chunk rather than being folded into the always-rendered base geometry.
    const field = emptyField();
    const posAt = (x: number) => ({ p: { x, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } });
    field.srf.push({
      fn: "zero.srf",
      id: 6,
      tag: "z",
      pos: posAt(200),
      lodDist: 0,
      srf: emptySrfModel(),
    });
    const { base, lodChunks } = partitionFieldForLod(field);
    expect(base.srf).toHaveLength(0);
    expect(lodChunks).toHaveLength(1);
    expect(lodChunks[0].lodDist).toBe(0);
    expect(lodChunks[0].center.x).toBe(200);
    expect(lodChunks[0].field.srf[0].id).toBe(6);
  });

  it("treats the real-data default LOD sentinel (10,000,000) as unlimited", () => {
    const field = emptyField();
    const posAt = (x: number) => ({ p: { x, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } });
    field.srf.push({
      fn: "c.srf",
      id: 3,
      tag: "c",
      pos: posAt(9000),
      lodDist: 10000000,
      srf: emptySrfModel(),
    });
    const { base, lodChunks } = partitionFieldForLod(field);
    expect(base.srf.map((s) => s.id)).toEqual([3]);
    expect(lodChunks).toHaveLength(0);
  });

  it("recurses into unlimited-LOD nested FLD children and composes world centers", () => {
    const inner = emptyField();
    const posAt = (x: number, z = 0) => ({ p: { x, y: 0, z }, a: { h: 0, p: 0, b: 0 } });
    inner.srf.push({
      fn: "nested.srf",
      id: 4,
      tag: "n",
      pos: posAt(100),
      lodDist: 2000,
      srf: emptySrfModel(),
    });
    const field = emptyField();
    field.fld.push({ fn: "child.fld", pos: posAt(1000), lodDist: 10000000, fld: inner });

    const { base, lodChunks } = partitionFieldForLod(field);
    // The unlimited-LOD fld wrapper survives in base only if it still has content;
    // its nested LOD-limited srf is pulled out into its own chunk with a composed center.
    expect(lodChunks).toHaveLength(1);
    expect(lodChunks[0].lodDist).toBe(2000);
    expect(lodChunks[0].center.x).toBe(1100);
    expect(base.fld).toHaveLength(0);
  });

  it("treats a whole LOD-limited FLD subtree as a single chunk without recursing further", () => {
    const inner = emptyField();
    const posAt = (x: number) => ({ p: { x, y: 0, z: 0 }, a: { h: 0, p: 0, b: 0 } });
    inner.srf.push({
      fn: "nested.srf",
      id: 5,
      tag: "n",
      pos: posAt(50),
      lodDist: 0,
      srf: emptySrfModel(),
    });
    const field = emptyField();
    field.fld.push({ fn: "child.fld", pos: posAt(1000), lodDist: 5000, fld: inner });

    const { base, lodChunks } = partitionFieldForLod(field);
    expect(base.fld).toHaveLength(0);
    expect(lodChunks).toHaveLength(1);
    expect(lodChunks[0].lodDist).toBe(5000);
    expect(lodChunks[0].center.x).toBe(1000);
    expect(lodChunks[0].field.fld[0].fld.srf[0].id).toBe(5);
  });
});
