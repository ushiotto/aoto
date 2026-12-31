import { expect, test } from "vitest";
import { NAMES } from "../../test/refusals";
import { padText } from "./pad";

test("a note that another pad plays is named as on the pads", () => {
  expect(padText({ name: "taken", of: { pad: 3, note: 36, low: 1, high: 127 } }, NAMES)).toBe(
    "C1 の強さ 1〜127 は、そのパッドがもう鳴らしています。別のノートか、重ならない強さにしてください",
  );
});

test("the number of pads is that of the table", () => {
  expect(padText({ name: "too_many" }, NAMES)).toBe("パッドは 64 個までです。足す前に、1 つ消してください");
});
