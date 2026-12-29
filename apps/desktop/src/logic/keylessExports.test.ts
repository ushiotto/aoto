import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { EXPORTS } from "./keylessExports";

test("an export can be done from the keyboard, and only one row sends anything", () => {
  expect(registryProblems(EXPORTS)).toEqual([]);
  expect(EXPORTS.filter(({ produces }) => produces.kind !== "ui").map(({ id }) => id)).toEqual(["export_start"]);
});
