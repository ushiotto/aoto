import { expect, test } from "vitest";
import { NAMES } from "../../test/refusals";
import type { ValueError } from "../../types";
import { valueText } from "./value";

const say = (why: ValueError) => valueText(why, NAMES);

const note = (of: "clip" | "new" | "copy") =>
  say({ name: "note", of: { note: of, number: 3, why: { name: "pitch" } } });
const early = (clip: number) =>
  say({ name: "placement", of: { placement: { clip }, why: { name: "too_early", of: { start: 2, by: 4 } } } });

test("the limits are those of the tables", () => {
  expect(say({ name: "tempo" })).toBe("テンポは 20 から 999 BPM です");
  expect(say({ name: "short_placement" })).toBe("配置が短すぎます。0.0625 拍は要ります");
  expect(say({ name: "metronome_level" })).toBe("メトロノームの音量は -60 から 6 dB です");
});

test("the length of a clip names the limit of what the clip holds", () => {
  const long = (most: number) => say({ name: "clip_length", of: { most } });
  expect(long(1024)).toBe("このクリップの長さは、0 より大きく 1024 拍までです");
  expect(long(16_384)).toBe("このクリップの長さは、0 より大きく 16384 拍までです");
});

test("a note says which one it is, and then what is wrong with it", () => {
  expect([note("clip"), note("new"), note("copy")]).toEqual([
    "ノート 3: 音の高さは 0 から 127 です",
    "足すノート 3: 音の高さは 0 から 127 です",
    "写すノート 3: 音の高さは 0 から 127 です",
  ]);
});

test("a placement that cannot go so far is named by its clip, if the screen shows it", () => {
  expect(early(60)).toBe("「Verse」は 2 拍から始まるので、4 拍ぶん前へは動かせません");
  expect(early(61)).toBe("その配置は 2 拍から始まるので、4 拍ぶん前へは動かせません");
});

test("what was found is said where it helps", () => {
  expect(say({ name: "map_range", of: { whole: true, from: 0, to: 4, found: 1.5 } })).toBe(
    "割り当ての範囲は 0 から 4 の整数です。1.5 にはできません",
  );
  expect(say({ name: "split", of: { start: 4, end: 8 } })).toBe(
    "分けるところは、配置の中 (4 拍から 8 拍) にしてください",
  );
  expect(say({ name: "no_such_beat", of: { signature: { numerator: 3, denominator: 4 }, found: 5 } })).toBe(
    "3/4 の小節の拍は、1 から 3 です。5 にはできません",
  );
  expect(say({ name: "long_name", of: { found: 300 } })).toMatch(/^名前が長すぎます。.*いまは 300 バイトです$/u);
  expect(say({ name: "unfit_name", of: { letter: 10 } })).toContain("(U+000A)");
});
