import { expect, test } from "vitest";
import { percentEdit, typedPercent } from "./percent";

test("a share is typed as a percentage, with or without the sign; what cannot be read is nothing", () => {
  expect(["12.5", "-3 %", "250", "", "x", "%"].map((typed) => typedPercent(typed))).toEqual([
    0.125,
    -0.03,
    2.5,
    null,
    null,
    null,
  ]);
  expect([0, 0.43629453, 1].map((value) => percentEdit(value))).toEqual(["0", "43.63", "100"]);
});
