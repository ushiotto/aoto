import { expect, test } from "vitest";
import { REFUSED } from "./keyRefused";
import { PANELS } from "./keyRefusedPanels";

test("every reason is a sentence of its own and has operations", () => {
  expect(new Set(REFUSED.map(({ why }) => why)).size).toBe(REFUSED.length);
  expect(
    REFUSED.map(({ why, operations }) => Math.min(why.length, operations.length)).filter((size) => size < 1),
  ).toEqual([]);
});

test("the operations of dialogs and panels are part of the list", () => {
  expect(REFUSED).toEqual(expect.arrayContaining([...PANELS]));
});
