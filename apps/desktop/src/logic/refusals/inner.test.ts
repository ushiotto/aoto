import { expect, test } from "vitest";
import { NAMES } from "../../test/refusals";
import { innerText, isInner } from "./inner";

test("a reason within a reason is said as it is", () => {
  const why = { name: "chain", of: { name: "no_instrument" } } as const;
  expect(isInner(why)).toBe(true);
  expect(innerText(why, NAMES)).toBe("トラックに、鳴る音源がありません");
  expect(isInner({ name: "nothing_to_undo" })).toBe(false);
});
