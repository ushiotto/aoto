import { expect, test } from "vitest";
import { clipParamText, foundText, longName, midText, mixText, shareText } from "./values";

test("numbers are as short as the screen writes them, and what is no number is said in words", () => {
  expect(foundText(Math.fround(0.1), "dB")).toBe("0.1 dB ");
  expect(foundText("saw")).toBe("saw ");
  expect([foundText("NaN"), foundText("inf"), foundText("-inf")]).toEqual([
    "数ではない値",
    "大きすぎる値",
    "小さすぎる値",
  ]);
  expect([midText(3, "拍"), midText("inf", "拍")]).toEqual([" 3 拍", "大きすぎる値"]);
  expect([shareText(0.25), shareText("NaN")]).toEqual(["25 % ", "数ではない値"]);
});

test("the ranges are those of the tables", () => {
  expect(mixText("音量", "volume_db", 9)).toBe("音量は -70 から 6 dB です。9 dB にはできません");
  expect(clipParamText("fine", 200)).toBe("「Fine」は -100 から 100 cent です。200 cent にはできません");
});

test("a long name says how much fits", () => {
  expect(longName("「A」", 255)).toBe("「A」の名前が長すぎます。255 バイトまでです (かなと漢字は 1 字 3 バイト)");
});
