// 曲の位置の読み書きの、答え合わせ。答え (src/test/rules/) は、アプリのもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it } from "vitest";
import { formatPosition, parsePosition } from "../logic/transport";
import { CHANGING_BORDERS, CHANGING_POSITIONS, POSITION_TEXTS, POSITIONS } from "./rules/positions";
import { lineAfter, lineUnder } from "../logic/songLines";
import { barHolding, changing, signatureAt, steady } from "../logic/timed";

it.each(POSITION_TEXTS)("the text '$text' is read as the CLI reads it", ({ text, read }) => {
  expect(parsePosition(text)).toEqual(read);
});

it.each(POSITIONS)("beat $beats in $signature is written as the app writes it", ({ beats, signature, shown }) => {
  expect(formatPosition(beats, steady(signature)).split(":").map(Number)).toEqual(shown);
});

it.each(CHANGING_POSITIONS)("beat $beats of a changing song is where the app counts it", (own) => {
  const { beats, signature, changes, shown, start, here } = own;
  const meter = changing(signature, changes);
  expect(formatPosition(beats, meter).split(":").map(Number)).toEqual(shown);
  expect(barHolding(meter, beats)).toEqual({ bar: shown[0], start });
  expect(signatureAt(meter, beats)).toEqual(here);
});

it.each(CHANGING_BORDERS)("the lines of $bars bars around beat $beats are where the app has them", (own) => {
  const { beats, bars, signature, changes, after, before } = own;
  const lines = { meter: changing(signature, changes), bars };
  expect(lineUnder(lines, beats)).toBe(before);
  // 線の上なら、その線 (アプリの「次の境界」は、いまの拍も入れる)。
  expect([beats, lineAfter(lines, beats)].find((beat) => lineUnder(lines, beat) === beat)).toBe(after);
});
