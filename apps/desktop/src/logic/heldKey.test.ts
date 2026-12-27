import { expect, test } from "vitest";
import { isAnother, pressesButtons, repeats } from "./heldKey";

const held = { key: "Enter", button: 1, operation: "track_arm" };

test("only the same key on the same button with the same operation goes on", () => {
  expect(isAnother(held, { ...held })).toBe(false);
  expect(isAnother(held, { ...held, operation: "record_start" })).toBe(true);
  expect(isAnother(held, { ...held, button: 2 })).toBe(true);
  expect(isAnother(held, { ...held, key: " " })).toBe(true);
  // 押し下げたところを見ていない (窓の外で押していた)。
  expect(isAnother(null, held)).toBe(true);
});

test("Enter and Space press a button", () => {
  expect(["Enter", " ", "a", "Escape"].filter((key) => pressesButtons(key))).toEqual(["Enter", " "]);
});

test("a held key steps the tempo again and again, but loads a preset once", () => {
  expect(["tempo_up", undefined, "preset_load"].map((operation) => repeats(operation))).toEqual([true, true, false]);
});
