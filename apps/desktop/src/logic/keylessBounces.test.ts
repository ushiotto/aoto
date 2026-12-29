import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { BOUNCES } from "./keylessBounces";

test("a bounce can be done from the keyboard, and only one row sends anything", () => {
  expect(registryProblems(BOUNCES)).toEqual([]);
  expect(BOUNCES.filter(({ produces }) => produces.kind !== "ui").map(({ id }) => id)).toEqual(["bounce_start"]);
});
