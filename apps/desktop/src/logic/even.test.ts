import { expect, test } from "vitest";
import { isEven } from "./even";

test("two things are even when every value is the very same, whichever of them has more", () => {
  const list = [1];
  const one: { a: number; list: number[]; more?: string } = { a: 1, list };
  expect(isEven(one, { a: 1, list })).toBe(true);
  expect(isEven(one, { a: 2, list })).toBe(false);
  expect(isEven(one, { a: 1, list: [1] })).toBe(false);
  expect(isEven(one, { ...one, more: "x" })).toBe(false);
  expect(isEven({ ...one, more: "x" }, one)).toBe(false);
  expect(isEven(one, { a: 2, list }, "a")).toBe(true);
});
