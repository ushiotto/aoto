import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { SOUNDS } from "./keylessSounds";

test("what is done with sounds can be done from the keyboard, and the rows are sound", () => {
  expect(registryProblems(SOUNDS)).toEqual([]);
  expect(SOUNDS.map(({ id }) => id)).toEqual(expect.arrayContaining(["clip_choose", "clip_shape", "asset_import"]));
});
