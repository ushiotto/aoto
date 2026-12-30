import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { flagWords, hasCliLine, wordsOf } from "./cliOrder";

test("every Command has a line, and nothing else has one", () => {
  expect(commandVariants().filter((variant) => !hasCliLine(variant))).toEqual([]);
  for (const other of ["show", "toString", ""]) expect(hasCliLine(other), other).toBe(false);
  expect(wordsOf("mapping_set_range")).toEqual(["mapping", "from", "to"]);
});

test("an option left out is not written, and a switch is written only when it is on", () => {
  const scene = { type: "arrange_scene", scene: { id: 1 }, start: { bar: 1, beat: 1, tick: 0 } } as const;
  expect(flagWords({ ...scene, length: null, rests: false })).toEqual([]);
  expect(flagWords({ ...scene, length: 4, rests: true })).toEqual(["--length=4", "--rests"]);
  const pad = { type: "pad_add", track: { id: 1 }, note: 36 } as const;
  expect(flagWords({ ...pad, low: 1, name: "-soft kick" })).toEqual(["--low=1", "--name='-soft kick'"]);
});
