import { expect, test } from "vitest";
import { NAMES } from "../../test/refusals";
import { macroText } from "./macro";

test("a macro is named with its rack, and its range is that of the control", () => {
  expect(macroText({ name: "macro_range", of: { id: 9, param: "cutoff_hz" } }, NAMES)).toBe(
    "「Bass ラック 1 マクロ 1 Bite」が「Cutoff」を動かす幅は、20 から 20000 Hz の中にしてください",
  );
});
