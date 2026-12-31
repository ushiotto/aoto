import { expect, test } from "vitest";
import { NAMES } from "../../test/refusals";
import { routingText } from "./routing";

test("both ends of a send are named", () => {
  expect(routingText({ name: "no_such_send", of: { from: 1, to: 2 } }, NAMES)).toBe(
    "「Bass」から「Room」へのセンドはありません。先に、センドを足してください",
  );
});

test("the level of a send has the range of the mixer", () => {
  expect(routingText({ name: "level", of: { param: "volume_db", allowed: "", found: 12 } }, NAMES)).toBe(
    "センドの量は -70 から 6 dB です。12 dB にはできません",
  );
});
