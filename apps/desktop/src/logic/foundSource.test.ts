import { expect, test } from "vitest";
import { parseSource, SOURCE_ATTRIBUTE, sourceAttribute } from "./foundSource";

test("the place names its track, and nothing else is a place", () => {
  expect(parseSource(sourceAttribute(10)[SOURCE_ATTRIBUTE])).toBe(10);
  for (const other of [null, undefined, "", "10x", "-1", "master"]) expect(parseSource(other)).toBeNull();
});
