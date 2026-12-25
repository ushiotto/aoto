import { expect, test } from "vitest";
import { settingsOf } from "../test/eqResponse";
import { BANDS, curvePath, type Band } from "./eqCurve";
import { bandText, handleAt, handleParams, handleReading, handleStyle, hzOf } from "./eqHandles";

const settings = settingsOf("all_bands");
function band(name: string): Band {
  const found = BANDS.find((candidate) => candidate.name === name);
  if (found === undefined) throw new Error(name);
  return found;
}

test("a handle stands at its frequency and gain; a cut stands on the 0 dB line", () => {
  // 500 Hz は、20 Hz から 20 kHz の対数の目盛りで 46.6 %。-8 dB は、±30 dB の枠で 63.3 %。
  expect(handleStyle(settings, band("Bell 1"))).toEqual({ left: "46.6%", top: "63.33%" });
  expect(handleAt(settings, band("Low cut")).y).toBe(0.5);
  expect(hzOf(settings, band("High cut"))).toBe(16_000);
  // 曲線の横の目盛りと、ハンドルの横の位置は同じ。
  expect(curvePath(settings, 48_000)).toContain(`L${Math.round(handleAt(settings, band("Bell 1")).x * 30_000) / 100} `);
});

test("the text says everything the band does, and that it is off", () => {
  expect(bandText(settings, band("Bell 1"))).toBe("500 Hz、-8 dB、Q 4");
  expect(bandText({ ...settings, eq_low_cut: "disabled" }, band("Low cut"))).toBe("40 Hz、Q 0.70710677、切");
});

test("a drag moves frequency and gain, a cut only its frequency, and with the modifier only Q", () => {
  expect(handleParams(band("Bell 1"), false)).toEqual(["eq_bell1_hz", "eq_bell1_db"]);
  expect(handleParams(band("High cut"), false)).toEqual(["eq_high_cut_hz"]);
  expect(handleParams(band("Bell 1"), true)).toEqual(["eq_bell1_q"]);
});

test("the handle follows the pointer: the frame's width is the whole frequency range, its height 60 dB", () => {
  const box = { width: 300, height: 120 };
  const read = (name: string, q: boolean, x: number, y: number) => handleReading(band(name), q, { x, y }, box);
  const [x0 = 0, y0 = 0] = read("Bell 1", false, 0, 0);
  const [x1 = 0, y1 = 0] = read("Bell 1", false, 300, -96);
  expect(x1 - x0).toBe(1);
  // 96 px 上 = 枠の 8 割 = 48 dB = ゲインの範囲いっぱい。
  expect(y1 - y0).toBeCloseTo(1);
  expect(read("Low cut", false, 150, 50)).toEqual([0.5]);
  expect(read("Bell 1", true, 150, -60)).toEqual([0.5]);
});
