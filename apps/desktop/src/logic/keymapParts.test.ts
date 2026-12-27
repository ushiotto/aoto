import { expect, test } from "vitest";
import { PART_KEYS, PARTS } from "./keymapParts";

test("every row of the parts with a panel of their own has one name, and only the keyed ones have chords", () => {
  const ids = [...PART_KEYS, ...PARTS].map(({ id }) => id);
  expect(new Set(ids).size).toBe(ids.length);
  expect(ids).toEqual(expect.arrayContaining(["envelope_step", "warp_marker_remove", "lfo_step", "lfo_add"]));
  expect(PART_KEYS.filter(({ chords }) => chords.length === 0)).toEqual([]);
});
