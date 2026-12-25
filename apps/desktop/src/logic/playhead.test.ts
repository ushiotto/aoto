import { expect, test } from "vitest";
import { playhead } from "../test/fixtures";
import { moves, positionAt, type Anchor } from "./playhead";

const NO_LOOP = { enabled: false, start: 0, end: 4 };

/** 120 BPM (1 拍 = 500 ms)、時刻 1000 に受け取った位置。 */
const anchor = (overrides: Partial<Anchor> = {}): Anchor => ({
  playhead: playhead({ beats: 2, rolling: true, at_ms: 77 }),
  receivedMs: 1000,
  tempo: 120,
  loop: NO_LOOP,
  ...overrides,
});

test("only a position the audio thread wrote, rolling or counting in, moves with time", () => {
  expect(moves(playhead({ rolling: true, at_ms: 0 }))).toBe(true);
  expect(moves(playhead({ rolling: false, count_in_left: 3, at_ms: 0 }))).toBe(true);
  expect(moves(playhead({ rolling: false, at_ms: 0 }))).toBe(false);
  // 時刻のない位置は「命じた位置」: 再生を頼んであっても、時間では進めない (音声の流れがない)。
  expect(moves(playhead({ rolling: true }))).toBe(false);
});

test("a rolling playhead advances by the tempo from the moment it was received", () => {
  expect(positionAt(anchor(), 1000)).toEqual({ beats: 2, countingIn: false });
  expect(positionAt(anchor(), 1500)).toEqual({ beats: 3, countingIn: false });
  expect(positionAt(anchor({ tempo: 60 }), 1500)).toEqual({ beats: 2.5, countingIn: false });
  // 時計が戻っても、受け取った位置より前には戻らない。
  expect(positionAt(anchor(), 900)).toEqual({ beats: 2, countingIn: false });
});

test("a held playhead stays where it is", () => {
  const held = anchor({ playhead: playhead({ beats: 6, rolling: false, at_ms: 77 }) });
  expect(positionAt(held, 99_999)).toEqual({ beats: 6, countingIn: false });
  const commanded = anchor({ playhead: playhead({ beats: 6, rolling: true }) });
  expect(positionAt(commanded, 99_999)).toEqual({ beats: 6, countingIn: false });
});

test("the loop wraps at its end, which is outside, onto its start", () => {
  const looped = anchor({ loop: { enabled: true, start: 1, end: 3 } });
  expect(positionAt(looped, 1499).beats).toBeCloseTo(2.998, 10);
  expect(positionAt(looped, 1500).beats).toBe(1);
  expect(positionAt(looped, 1750).beats).toBe(1.5);
  // 何周しても、範囲の中。
  expect(positionAt(looped, 1500 + 1000 * 7 + 250).beats).toBe(1.5);
  // ループを切ってあれば、折り返さない。
  expect(positionAt(anchor({ loop: { enabled: false, start: 1, end: 3 } }), 1750).beats).toBe(3.5);
});

test("a playhead before the loop plays into it, and one past its end does not wrap", () => {
  const before = anchor({
    playhead: playhead({ beats: 0, rolling: true, at_ms: 0 }),
    loop: { enabled: true, start: 2, end: 3 },
  });
  expect(positionAt(before, 2000).beats).toBe(2);
  expect(positionAt(before, 2750).beats).toBe(2.5);
  const past = anchor({
    playhead: playhead({ beats: 3, rolling: true, at_ms: 0 }),
    loop: { enabled: true, start: 1, end: 3 },
  });
  expect(positionAt(past, 2000).beats).toBe(5);
});

test("during a count-in the song does not move, and it starts when the count is over", () => {
  const counting = anchor({ playhead: playhead({ beats: 4, rolling: false, count_in_left: 3, at_ms: 0 }) });
  expect(positionAt(counting, 1000)).toEqual({ beats: 4, countingIn: true });
  expect(positionAt(counting, 2499)).toEqual({ beats: 4, countingIn: true });
  expect(positionAt(counting, 2500)).toEqual({ beats: 4, countingIn: false });
  expect(positionAt(counting, 3000)).toEqual({ beats: 5, countingIn: false });
});
