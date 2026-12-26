import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { hasCliLine, POSITIONALS } from "./cliOrder";

test("every Command has its arguments in order, and nothing else has a line", () => {
  expect(Object.keys(POSITIONALS).toSorted()).toEqual(commandVariants().toSorted());
  expect(commandVariants().every((variant) => hasCliLine(variant))).toBe(true);
  for (const other of ["show", "toString", ""]) expect(hasCliLine(other), other).toBe(false);
  expect(POSITIONALS.mapping_set_range).toEqual(["mapping", "from", "to"]);
});
