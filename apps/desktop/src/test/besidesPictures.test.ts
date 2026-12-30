// 画像の違いに埋もれないこと: 落ちたわけのうち、画像でないものだけを、最後にまとめる (visual/besidesPictures.ts)。
import { expect, test } from "vitest";
import { besidesPictures } from "../../visual/besidesPictures";

const MISSING = "Error: A snapshot doesn't exist at /x/chain-wavetable.png, writing actual.";
const DIFFERENT = "Error: 画面が基準の画像と違います。\n\nexpect(page).toHaveScreenshot(expected) failed";
const SPILL = [
  "\u001B[31mError: 配置が崩れている要素があります (下の一覧)。\u001B[39m",
  "expect(received).toEqual(expected)",
  "- Expected  - 1",
  "+ Received  + 2",
  "- Array []",
  "+ Array [",
  '+   "あふれている: <figure.wave> の中身が横に 14px はみ出している",',
  "+ ]",
].join("\n");

test("what is no picture is said apart, also when the picture of the same test is missing", () => {
  expect(
    besidesPictures([
      { name: "a", errors: [DIFFERENT] },
      { name: "b", errors: [SPILL, MISSING] },
    ]),
  ).toBe(
    [
      "画像の違いのほかに、直すところが 1 件あります (基準の画像を新しくしても直りません):",
      "- b",
      "    Error: 配置が崩れている要素があります (下の一覧)。",
      '      "あふれている: <figure.wave> の中身が横に 14px はみ出している",',
    ].join("\n"),
  );
  expect(besidesPictures([{ name: "a", errors: [DIFFERENT, MISSING] }])).toBeNull();
});
