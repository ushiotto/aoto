import { expect, test } from "vitest";
import { project, transport } from "../test/fixtures";
import type { SongPosition, TimeSignature } from "../types";
import {
  DENOMINATORS,
  denominatorOf,
  formatCountIn,
  formatLevel,
  formatPosition,
  formatSignature,
  parsePosition,
  setDenominator,
  setLoopRange,
  START,
  stepClickLevel,
  stepCountIn,
  stepNumerator,
  STOP,
  TOGGLE,
  toggleClick,
  toggleLoop,
} from "./transport";
import { steady } from "./timed";

const FOUR_FOUR = { numerator: 4, denominator: 4 };
const SEVEN_EIGHT = { numerator: 7, denominator: 8 };
const SIX_EIGHT = { numerator: 6, denominator: 8 };

test("play and stop are runtime commands without arguments", () => {
  expect(START).toEqual({ type: "transport_start" });
  expect(STOP).toEqual({ type: "transport_stop" });
  expect(TOGGLE).toEqual({ type: "transport_toggle" });
});

test("the toggles send the opposite of what the project holds when they are sent", () => {
  const off = project();
  const on = project({
    transport: transport({
      loop: { enabled: true, start: 0, end: 4 },
      metronome: { enabled: true, level_db: -12, count_in_bars: 0 },
    }),
  });
  expect(toggleLoop(off)).toEqual({ type: "loop_set_enabled", enabled: true });
  expect(toggleLoop(on)).toEqual({ type: "loop_set_enabled", enabled: false });
  expect(toggleClick(off)).toEqual({ type: "metronome_set_enabled", enabled: true });
  expect(toggleClick(on)).toEqual({ type: "metronome_set_enabled", enabled: false });
});

test("the signature is edited one part at a time and keeps the other part", () => {
  const waltz = project({ transport: transport({ time_signature: { numerator: 3, denominator: 8 } }) });
  expect(stepNumerator(1)(waltz)).toEqual({ type: "time_signature_set", numerator: 4, denominator: 8 });
  expect(stepNumerator(-1)(waltz)).toEqual({ type: "time_signature_set", numerator: 2, denominator: 8 });
  expect(setDenominator("16")(waltz)).toEqual({ type: "time_signature_set", numerator: 3, denominator: 16 });
  // 範囲の外 (0、65) も、そのまま送る: 断るのはアプリ (画面と CLI で、同じ答えになる)。
  const one = project({ transport: transport({ time_signature: { numerator: 1, denominator: 4 } }) });
  expect(stepNumerator(-1)(one)).toEqual({ type: "time_signature_set", numerator: 0, denominator: 4 });
});

/** メトロノームが、この音量・この小節数の文書。 */
const click = (level_db: number, count_in_bars: number) =>
  project({ transport: transport({ metronome: { enabled: false, level_db, count_in_bars } }) });

test("the metronome level and the count-in are stepped from what the project holds, and only the app checks the range", () => {
  expect(stepClickLevel(1)(click(-12, 0))).toEqual({ type: "metronome_set_level", db: -11 });
  expect(stepClickLevel(-1)(click(-6.5, 0))).toEqual({ type: "metronome_set_level", db: -7.5 });
  expect(stepClickLevel(1)(click(6, 0))).toEqual({ type: "metronome_set_level", db: 7 });
  expect(stepClickLevel(-1)(click(-60, 0))).toEqual({ type: "metronome_set_level", db: -61 });
  expect(stepCountIn(1)(click(-12, 0))).toEqual({ type: "count_in_set", bars: 1 });
  expect(stepCountIn(-1)(click(-12, 1))).toEqual({ type: "count_in_set", bars: 0 });
  expect(stepCountIn(1)(click(-12, 4))).toEqual({ type: "count_in_set", bars: 5 });
  // 0 は「数えない」。それより少ない小節数は、依頼に書けない (0 以上の整数)。
  expect(stepCountIn(-1)(click(-12, 0))).toBeNull();
});

test("the level and the count-in are shown short", () => {
  expect([-12, -6.5, -6.54, 0, -0.04, 6].map((db) => formatLevel(db))).toEqual(["-12", "-6.5", "-6.5", "0", "0", "6"]);
  expect([0, 1, 4].map((bars) => formatCountIn(bars))).toEqual(["off", "1", "4"]);
});

test("every denominator the core accepts can be chosen and shown", () => {
  expect(DENOMINATORS.map(Number)).toEqual([1, 2, 4, 8, 16, 32, 64]);
  for (const choice of DENOMINATORS) {
    expect(denominatorOf({ numerator: 4, denominator: Number(choice) })).toBe(choice);
  }
  expect(formatSignature(SEVEN_EIGHT)).toBe("7/8");
});

test("a position is read as bar:beat:tick or as beats, like the CLI reads it", () => {
  expect(parsePosition("3:2:120")).toEqual({ bar: 3, beat: 2, tick: 120 });
  expect(parsePosition("3:2")).toEqual({ bar: 3, beat: 2, tick: 0 });
  expect(parsePosition(" 2:1:000 ")).toEqual({ bar: 2, beat: 1, tick: 0 });
  expect(parsePosition("9.5")).toBe(9.5);
  expect(parsePosition("0")).toBe(0);
  for (const wrong of ["", "a", "3:", ":2", "3:2:1:0", "-1", "-1:1", "1.5:1", "3:2:1.5", "NaN", "Infinity", "1e3"]) {
    expect(parsePosition(wrong), wrong).toBeNull();
  }
});

test("beats are shown as bar:beat:tick in the signature of the project", () => {
  expect(formatPosition(0, steady(FOUR_FOUR))).toBe("1:1:000");
  expect(formatPosition(9, steady(FOUR_FOUR))).toBe("3:2:000");
  expect(formatPosition(9, steady({ numerator: 3, denominator: 4 }))).toBe("4:1:000");
  // 6/8 と 7/8 の「拍」は 8 分音符 (半拍 = 240 tick)。
  expect(formatPosition(6.5, steady(SIX_EIGHT))).toBe("3:2:000");
  expect(formatPosition(3.75, steady(SEVEN_EIGHT))).toBe("2:1:120");
  // tick に満たない端数は切り捨てる。2 進の小数の誤差では、下に落ちない。
  expect(formatPosition(3.999_999, steady(FOUR_FOUR))).toBe("1:4:479");
  expect(formatPosition(0.1, steady(FOUR_FOUR))).toBe("1:1:048");
  expect(formatPosition(0.3, steady(FOUR_FOUR))).toBe("1:1:144");
  expect(formatPosition(-1, steady(FOUR_FOUR))).toBe("1:1:000");
});

/** 位置を、拍に直す (アプリがすることを、ここで)。 */
function beatsOf(position: SongPosition | null, signature: TimeSignature): number | null {
  if (position === null || typeof position === "number") return position;
  const unit = 4 / signature.denominator;
  return ((position.bar - 1) * signature.numerator + (position.beat - 1)) * unit + position.tick / 480;
}

test("what is shown reads back as the same position", () => {
  for (const signature of [FOUR_FOUR, SEVEN_EIGHT, SIX_EIGHT, { numerator: 5, denominator: 2 }]) {
    for (const beats of [0, 3.5, 8.75, 123.25, 1000]) {
      const shown = formatPosition(beats, steady(signature));
      expect(beatsOf(parsePosition(shown), signature), `${shown} in ${formatSignature(signature)}`).toBe(beats);
    }
  }
});

test("the loop range is sent as it was typed, and not at all if either end cannot be read", () => {
  const now = project({ transport: transport({ loop: { enabled: true, start: 0.101, end: 200.0003 } }) });
  const [second, fourth] = [
    { bar: 2, beat: 1, tick: 0 },
    { bar: 4, beat: 1, tick: 120 },
  ];
  const range = (texts: { from?: string; to?: string }) => setLoopRange(texts)?.(now);
  expect(range({ from: "2:1", to: "4:1:120" })).toEqual({ type: "loop_set", start: second, end: fourth });
  expect(range({ from: "0", to: "9.5" })).toEqual({ type: "loop_set", start: 0, end: 9.5 });
  expect(range({ from: "2:1", to: "" })).toBeUndefined();
  expect(range({ from: "x" })).toBeUndefined();
  // 打っていない側は、送る直前の範囲の、表示が切り捨てた端数まで。
  expect(range({ to: "4:1:120" })).toEqual({ type: "loop_set", start: 0.101, end: fourth });
  expect(range({ from: "2:1" })).toEqual({ type: "loop_set", start: second, end: 200.0003 });
});
