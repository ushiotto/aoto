import { expect, test } from "vitest";
import { NAMES } from "../../test/refusals";
import { rackText } from "./rack";

test("a rack, its chains and its devices are named", () => {
  expect(rackText({ name: "leaves", of: { rack: 7, device: 104, first: 4, last: 4 } }, NAMES)).toBe(
    "「Bass 4 Filter」は「Bass ラック 1」のチェーンの中です。同じチェーンの中で動かすか、行き先のチェーンを選んでください",
  );
  expect(rackText({ name: "gain", of: { chain: 8 } }, NAMES)).toBe(
    "「Bass ラック 1 チェーン 1 Dry」の音量は -70 から 6 dB です",
  );
});

test("what concerns a macro is said there", () => {
  expect(rackText({ name: "too_many_macros", of: { rack: 7 } }, NAMES)).toBe("マクロは、ラック 1 つに 8 個までです");
});
