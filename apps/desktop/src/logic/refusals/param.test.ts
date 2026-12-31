import { expect, test } from "vitest";
import { paramText } from "./param";

const allowed = "";

test("a value out of the range says the range with its unit, and whether it can be off", () => {
  expect(paramText({ name: "out_of_range", of: { param: "cutoff_hz", allowed, found: 5 } })).toBe(
    "「Cutoff」は 20 から 20000 Hz です。5 Hz にはできません",
  );
  expect(paramText({ name: "out_of_range", of: { param: "crush_bits", allowed, found: 99 } })).toMatch(
    /^「Bits」は \d+ から \d+ bit か「オフ」です。99 bit にはできません$/u,
  );
});

test("a choice says what there is to choose", () => {
  expect(paramText({ name: "not_a_choice", of: { param: "filter", allowed, found: 3 } })).toMatch(
    /^「\w+」は off・.* から選びます。3 は選べません$/u,
  );
});
