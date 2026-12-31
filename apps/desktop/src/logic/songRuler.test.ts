import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { project, transport } from "../test/fixtures";
import { commandsOf } from "./action";
import {
  lineBeside,
  liveRuler,
  pressedLine,
  pressRuler,
  pulledRange,
  pullRuler,
  setLoop,
  type Scale,
} from "./songRuler";
import { steady } from "./timed";

const FOUR = steady({ numerator: 4, denominator: 4 });
/** 1 小節 = 100 px (線は小節ごと)。 */
const BARS: Scale = { seen: { start: 0, end: 32 }, width: 800, meter: FOUR };
/** 1 拍 = 100 px (線は拍ごと)。 */
const BEATS: Scale = { seen: { start: 8, end: 16 }, width: 800, meter: FOUR };
const LOOP = { start: 8, end: 16 };
const pulled = (from: number, to: number, scale = BARS, fine = false) =>
  pulledRange(pullRuler(pressRuler(from, scale, LOOP), { x: to, fine }, scale), scale);

const line = (x: number, scale: Scale, fine: boolean) =>
  pressedLine(pullRuler(pressRuler(x, scale, LOOP), { x, fine }, scale), scale);

test("a press goes to the nearest line drawn, or the nearest beat", () => {
  expect([line(140, BARS, false), line(160, BARS, false)]).toEqual([4, 8]);
  expect([line(140, BARS, true), line(140, BEATS, false)]).toEqual([6, 9]);
});

test("a hand that hardly moves has pulled nothing", () => {
  expect(pulled(500, 504)).toBeNull();
  const hold = pullRuler(pressRuler(500, BARS, LOOP), { x: 520, fine: false }, BARS);
  // 1 度動かしたら、戻しても、押しただけにはならない。
  expect(pullRuler(hold, { x: 501, fine: false }, BARS).to).not.toBeNull();
});

test("a pull in either way spans the lines around it, at least one apart", () => {
  expect(pulled(510, 690)).toEqual({ start: 20, end: 28 });
  expect(pulled(690, 510)).toEqual({ start: 20, end: 28 });
  expect(pulled(510, 520)).toEqual({ start: 20, end: 24 });
  expect(pulled(510, 500)).toEqual({ start: 16, end: 20 });
  expect(pulled(20, 10)).toEqual({ start: 0, end: 4 });
  expect(pulled(510, 540, BARS, true)).toEqual({ start: 20, end: 22 });
});

test("an end of the loop is moved alone, and never past the other", () => {
  expect(pulled(403, 590)).toEqual({ start: 8, end: 24 });
  expect(pulled(403, 10)).toEqual({ start: 8, end: 12 });
  expect(pulled(198, 90)).toEqual({ start: 4, end: 16 });
  expect(pulled(198, 790)).toEqual({ start: 12, end: 16 });
});

test("the other end is the one the loop has when it is sent, and the loop is not switched on", () => {
  const now = project({ transport: transport({ loop: { enabled: false, start: 2, end: 20 } }) });
  expect(commandsOf(setLoop({ start: 8, end: 24 }, "end"), now)).toEqual([{ type: "loop_set", start: 2, end: 24 }]);
  expect(commandsOf(setLoop({ start: 4, end: 16 }, "start"), now)).toEqual([{ type: "loop_set", start: 4, end: 20 }]);
  expect(commandsOf(setLoop({ start: 4, end: 16 }, null), now)).toEqual([{ type: "loop_set", start: 4, end: 16 }]);
  expect(commandsOf(setLoop({ start: 0, end: 1 }, "end"), now)).toEqual([]);
});

test("a hold ends when the loop or the signature becomes another", () => {
  const hold = pressRuler(500, BARS, LOOP);
  expect(liveRuler(hold, { ...LOOP }, { ...FOUR })).toBe(hold);
  expect(liveRuler(hold, { start: 8, end: 20 }, FOUR)).toBeNull();
  expect(liveRuler(hold, LOOP, steady({ numerator: 3, denominator: 4 }))).toBeNull();
});

/** 18 拍の曲の、前と次の線。 */
const beside = (beats: number, rolling = false) =>
  ([-1, 1] as const).map((direction) => lineBeside({ beats, rolling }, direction, BARS, 18));

test("the lines beside a place; just past one while it plays, back is the one before", () => {
  expect([beside(8), beside(8.5), beside(0)]).toEqual([
    [4, 12],
    [8, 12],
    [0, 4],
  ]);
  expect([beside(8.5, true), beside(10, true)]).toEqual([
    [4, 12],
    [8, 12],
  ]);
});

test("the next line is never past the end of the song, and from there on there is none", () => {
  expect([beside(15), beside(17), beside(18), beside(40)]).toEqual([
    [12, 16],
    [16, 18],
    [16, null],
    [18, null],
  ]);
});

/** でたらめな拡大・拍子・手で決めた範囲の、おかしいところ。 */
function strayRange(seed: number): string | null {
  const roll = dice(seed);
  const start = roll() * 500;
  const signature = { numerator: 1 + Math.floor(roll() * 12), denominator: 2 ** Math.floor(roll() * 5) };
  const scale = {
    seen: { start, end: start + 1 + roll() * 2000 },
    width: 300 + roll() * 1500,
    meter: steady(signature),
  };
  const loop = { start: roll() * 400, end: 500 + roll() * 400 };
  const pressed = pressRuler(roll() * scale.width, scale, loop);
  const hold = pullRuler(pressed, { x: (roll() * 1.4 - 0.2) * scale.width, fine: roll() < 0.5 }, scale);
  const range = pulledRange(hold, scale);
  if (range === null) return null;
  const isOnLine = (beat: number) =>
    Math.abs((beat * signature.denominator) / 4 - Math.round((beat * signature.denominator) / 4)) < 1e-6;
  const isWhole = (hold.end === "start" || isOnLine(range.end)) && (hold.end === "end" || isOnLine(range.start));
  return range.start >= 0 && range.end > range.start && isWhole ? null : JSON.stringify({ seed, range });
}

test("whatever the zoom, the signature and the hand, a range is made of lines and is not empty", () => {
  const seeds = Array.from({ length: 500 }, (_, at) => at + 1);
  expect(seeds.map((seed) => strayRange(seed)).filter((stray) => stray !== null)).toEqual([]);
});
