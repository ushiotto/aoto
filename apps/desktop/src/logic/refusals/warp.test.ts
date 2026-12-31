import { expect, test } from "vitest";
import { warpText } from "./warp";

test("the tempo between two markers is said with the range it must keep", () => {
  expect(warpText({ name: "tempo_out_of_range", of: { from: 1, to: 2, found: 1200 } })).toBe(
    "マーカーのあいだの、もとのテンポが 1200 BPM になります。20 から 999 BPM に収まるように置いてください",
  );
});

test("a marker that is not there says how many there are", () => {
  expect(warpText({ name: "no_such_marker", of: { marker: 5, count: 3 } })).toBe(
    "マーカー 5 はありません。このクリップのマーカーは 3 個です",
  );
});
