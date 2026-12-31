// 基準の画像が、際限なく増えないこと。1 枚は窓全体なので、小さな部品を 1 つ変えると、それの写る画像がすべて変わる。
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { SRC } from "./sources";

/** 窓の大きさ 2 つを合わせた枚数の上限。 */
const MOST_PICTURES = 400;
const pictures = readdirSync(join(SRC, "../visual/baseline"), { recursive: true }).filter((name) =>
  String(name).endsWith(".png"),
);

test("the baseline pictures stay few enough to look at", () => {
  expect(pictures.length, "基準の画像が見つかりません (visual/baseline)。").toBeGreaterThan(0);
  expect(
    pictures.length,
    `基準の画像が ${MOST_PICTURES} 枚を超えました。撮る状態 (visual/shots.ts) を足す前に、いまある状態に一緒に写せないか、もう要らない状態がないかを見てください。どれも要るなら、この上限を上げます。`,
  ).toBeLessThanOrEqual(MOST_PICTURES);
});
