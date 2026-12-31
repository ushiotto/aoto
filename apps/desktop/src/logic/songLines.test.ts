import { expect, test } from "vitest";
import { dice } from "../test/dice";
import {
  gapAt,
  lineAfter,
  lineBefore,
  lineNear,
  linesFrom,
  linesIn,
  lineUnder,
  NARROWEST,
  type Lines,
} from "./songLines";
import { changing, steady } from "./timed";

const FOUR = { numerator: 4, denominator: 4 };
const THREE = { numerator: 3, denominator: 4 };
const SEVEN = { numerator: 7, denominator: 8 };
// 4/4 が 2 小節 (0, 4)、3/4 が 3 小節めの頭から (8, 11, 14 の途中 16 まで)、そこから 7/8 (16, 19.5, …)。
const SONG = changing(FOUR, [
  { start: 8, signature: THREE },
  { start: 16, signature: SEVEN },
]);
const BARS: Lines = { meter: SONG, bars: 1 };
const PAIRS: Lines = { meter: SONG, bars: 2 };
const BEATS: Lines = { meter: SONG, bars: null };

test("the lines of the bars start again where the signature changes", () => {
  expect(linesFrom(BARS, 0, 23)).toEqual([
    { beat: 0, bar: 1 },
    { beat: 4, bar: 2 },
    { beat: 8, bar: 3 },
    { beat: 11, bar: 4 },
    { beat: 14, bar: 5 },
    { beat: 16, bar: 6 },
    { beat: 19.5, bar: 7 },
  ]);
  // 番号は、曲の頭から数える: 1・3・5・7 小節め。
  expect(linesFrom(PAIRS, 1, 23).map(({ beat }) => beat)).toEqual([8, 14, 19.5]);
  expect(linesFrom(BEATS, 14, 17.5)).toEqual([
    { beat: 14, bar: 5 },
    { beat: 15, bar: null },
    { beat: 16, bar: 6 },
    { beat: 16.5, bar: null },
    { beat: 17, bar: null },
  ]);
});

test("the nearest, the next and the last line are found on both sides of a change", () => {
  expect([15, 14.9, 15.1, 17.7, 17.8, -3].map((beat) => lineNear(BARS, beat))).toEqual([16, 14, 16, 16, 19.5, 0]);
  expect([14, 15.5, 16].map((beat) => lineAfter(BARS, beat))).toEqual([16, 16, 19.5]);
  expect([16, 16.1, 8, 0].map((beat) => lineBefore(BARS, beat))).toEqual([14, 16, 4, 0]);
  // 線を過ぎてすぐなら、その前の線。
  expect(lineBefore(BARS, 16.1, 0.25)).toBe(14);
  expect([0, 8, 15, 16].map((beat) => gapAt(BARS, beat))).toEqual([4, 3, 3, 3.5]);
});

test("a tiny error of the numbers does not count the line one stands on as the next one", () => {
  expect(lineAfter(BARS, 16 - 1e-9)).toBe(19.5);
  expect(lineBefore(BARS, 11 + 1e-9)).toBe(8);
});

test("the lines are as far apart as the shortest bar in sight needs", () => {
  // 7/8 が見えなければ、8 分音符の間は要らない。
  expect(linesIn({ start: 0, end: 8 }, 400, SONG).bars).toBeNull();
  expect(linesIn({ start: 0, end: 8 }, 400, steady(SEVEN)).bars).toBe(1);
  expect(linesIn({ start: 0, end: 8 }, 300, SONG).bars).toBe(1);
  expect(linesIn({ start: 0, end: 64 }, 400, SONG).bars).toBe(4);
});

type Roll = () => number;
const signatureOf = (roll: Roll, beats: number, units: number) => ({
  numerator: 1 + Math.floor(roll() * beats),
  denominator: 2 ** Math.floor(roll() * units),
});
/** 線の上か、どこか。 */
const beatOn = (roll: Roll, onLine: number, anywhere: number) => (roll() < 0.35 ? onLine : roll() * anywhere);

/** 途中で変わらない拍子の、線の間。前は、いつもこれ 1 つの倍数だった。 */
function evenSong(seed: number) {
  const roll = dice(seed);
  const signature = signatureOf(roll, 12, 5);
  const bars = roll() < 0.3 ? null : 2 ** Math.floor(roll() * 4);
  const [unit, length] = [4 / signature.denominator, (signature.numerator * 4) / signature.denominator];
  const step = bars === null ? unit : bars * length;
  return { lines: { meter: steady(signature), bars }, step, beat: beatOn(roll, Math.floor(roll() * 40) * step, 400) };
}

test("in a song of one signature the lines are the multiples of one step, to the bit", () => {
  for (let seed = 1; seed <= 2_000; seed += 1) {
    const { lines, step, beat } = evenSong(seed);
    expect(lineNear(lines, beat)).toBe(Math.round(beat / step) * step);
    expect(lineAfter(lines, beat)).toBe((Math.floor(beat / step + 1e-6) + 1) * step);
    expect(lineBefore(lines, beat)).toBe(Math.max(0, (Math.ceil(beat / step - 1e-6) - 1) * step));
    expect(gapAt(lines, beat)).toBe(step);
  }
});

const headBefore = (written: readonly number[], beat: number) => written.findLast((line) => line < beat) ?? 0;

/** 途中で変わる曲と、その小節の頭を、頭から 1 つずつ書き出したもの (`bars` 小節ごと)。 */
function writtenSong(seed: number) {
  const roll = dice(seed);
  const first = signatureOf(roll, 7, 4);
  let start = 0;
  const changes = Array.from({ length: Math.floor(roll() * 5) }, () => {
    start += (1 + Math.floor(roll() * 30)) / 2;
    return { start, signature: signatureOf(roll, 7, 4) };
  });
  const bars = 2 ** Math.floor(roll() * 3);
  const written: number[] = [];
  let [at, own] = [0, first];
  const waiting = [...changes];
  for (let number = 0; at < 700; number += 1) {
    if (number % bars === 0) written.push(at);
    const end = at + (own.numerator * 4) / own.denominator;
    const soon = (waiting[0]?.start ?? Infinity) <= end ? waiting.shift() : undefined;
    at = soon?.start ?? end;
    own = soon?.signature ?? own;
  }
  const near = written.filter((beat) => beat < 90);
  const beat = beatOn(roll, near[Math.floor(roll() * near.length)] ?? 0, 90);
  return { lines: { meter: changing(first, changes), bars }, written, beat };
}

test("in any song the lines are the bars written out one by one", () => {
  for (let seed = 1; seed <= 2_000; seed += 1) {
    const { lines, written, beat } = writtenSong(seed);
    expect(linesFrom(lines, 0, 100).map((line) => line.beat)).toEqual(written.filter((line) => line < 100));
    expect(lineUnder(lines, beat)).toBe(written.findLast((line) => line <= beat));
    expect(lineAfter(lines, beat)).toBe(written.find((line) => line > beat));
    expect(lineBefore(lines, beat)).toBe(headBefore(written, beat));
  }
});

/** 40 拍を `width` に描いたときの、次の線に近すぎる線。 */
function crowded(width: number): number[] {
  const lines = linesFrom(linesIn({ start: 0, end: 40 }, width, SONG), 0, 40);
  const room = (at: number) => (((lines[at + 1]?.beat ?? 100) - (lines[at]?.beat ?? 0)) / 40) * width;
  return lines.filter((_, at) => room(at) < NARROWEST - 1e-6).map(({ beat }) => beat);
}

test("no two lines in sight are too close, except where a bar is cut short", () => {
  // 狭いのは、7/8 に変わる 16 拍めの手前で、短く終わる 5 小節めだけ。
  expect([300, 700, 900, 1500].map((width) => crowded(width))).toEqual([[], [14], [14], []]);
});
