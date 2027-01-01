import { expect, test } from "vitest";
import { CUTOFF, NAMES } from "../../test/refusals";
import { envelopeText } from "./envelope";

const missing = (device: number) =>
  envelopeText({ name: "no_such_target", of: { target: { ...CUTOFF, device } } }, NAMES);

test("a point out of the clip says how far it may go", () => {
  expect(envelopeText({ name: "out_of_time", of: { found: 9.5, last: 8 } }, NAMES)).toBe(
    "点を置けるのは 0 拍から 8 拍までです。9.5 拍には置けません",
  );
});

test("a bend out of range says what was written and both ways of writing it", () => {
  expect(envelopeText({ name: "bend_out_of_range", of: { found: 1.5 } }, NAMES)).toBe(
    "線の曲がりは -100 % から 100 % までです (CLI では -1 から 1)。1.5 にはできません",
  );
  expect(envelopeText({ name: "bend_out_of_range", of: { found: "NaN" } }, NAMES)).toContain(
    "数ではない値にはできません",
  );
});

test("what the line would move is named, and a target that is gone is only that", () => {
  expect(envelopeText({ name: "twice", of: { target: CUTOFF } }, NAMES)).toBe(
    "「Bass 4 Filter」の「Cutoff」のエンベロープが 2 つあります",
  );
  expect(missing(104)).toBe("エンベロープの先の「Bass 4 Filter」の「Cutoff」がありません");
  expect(missing(999)).toBe("そのデバイスは、もうありません");
});
