import { expect, test } from "vitest";
import { playhead, view } from "../test/fixtures";
import { clipProgress } from "./launch";
import { corrected, moves, positionAt, type Anchor } from "./playhead";
import { songTempo } from "./songTempo";

const NO_LOOP = { enabled: false, start: 0, end: 4 };

/** 120 BPM (1 拍 = 500 ms)、時刻 1000 に受け取った位置。 */
const anchor = (overrides: Partial<Anchor> = {}): Anchor => ({
  playhead: playhead({ beats: 2, rolling: true, at_ms: 77 }),
  receivedMs: 1000,
  tempo: songTempo(120),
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
  expect(positionAt(anchor(), 1000)).toEqual({ beats: 2, unwrapped: 2, played: null, countingIn: false });
  expect(positionAt(anchor(), 1500)).toEqual({ beats: 3, unwrapped: 3, played: null, countingIn: false });
  expect(positionAt(anchor({ tempo: songTempo(60) }), 1500)).toEqual({
    beats: 2.5,
    unwrapped: 2.5,
    played: null,
    countingIn: false,
  });
  // 時計が戻っても、受け取った位置より前には戻らない。
  expect(positionAt(anchor(), 900)).toEqual({ beats: 2, unwrapped: 2, played: null, countingIn: false });
});

test("a held playhead stays where it is", () => {
  const held = anchor({ playhead: playhead({ beats: 6, rolling: false, at_ms: 77 }) });
  expect(positionAt(held, 99_999)).toEqual({ beats: 6, unwrapped: 6, played: null, countingIn: false });
  const commanded = anchor({ playhead: playhead({ beats: 6, rolling: true }) });
  expect(positionAt(commanded, 99_999)).toEqual({ beats: 6, unwrapped: 6, played: null, countingIn: false });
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

test("the beat a clip counts from goes on across the wrap", () => {
  const looped = anchor({ loop: { enabled: true, start: 1, end: 3 } });
  expect(positionAt(looped, 1750)).toEqual({ beats: 1.5, unwrapped: 3.5, played: null, countingIn: false });
  // 8 拍のクリップ (頭は 0 拍め) は、4 拍のループの 2 周めに、後半を鳴らす。
  const bars = anchor({
    playhead: playhead({ beats: 0, rolling: true, at_ms: 0 }),
    loop: { ...NO_LOOP, enabled: true },
  });
  const second = positionAt(bars, 1000 + 500 * 5);
  expect([second.beats, clipProgress(second.unwrapped, 0, 8)]).toEqual([1, 5 / 8]);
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
  expect(positionAt(counting, 1000)).toEqual({ beats: 4, unwrapped: 4, played: null, countingIn: true });
  expect(positionAt(counting, 2499)).toEqual({ beats: 4, unwrapped: 4, played: null, countingIn: true });
  expect(positionAt(counting, 2500)).toEqual({ beats: 4, unwrapped: 4, played: 0, countingIn: false });
  expect(positionAt(counting, 3000)).toEqual({ beats: 5, unwrapped: 5, played: 0.5, countingIn: false });
});

// エンジンの `ten_thousand_passes_of_a_loop_stay_on_the_exact_timeline` (crates/aoto-engine/tests/transport.rs) と同じ数:
// 137 BPM・48 kHz で 1/4 拍を 9,999 回折り返したところ。どちらの周期も、範囲の長さちょうどなので、ずれない。
test("after ten thousand passes of a loop the screen is where the engine is", () => {
  const LAST_FRAME = 52_550_001;
  const looped = anchor({
    playhead: playhead({ beats: 0, rolling: true, at_ms: 0 }),
    receivedMs: 0,
    tempo: songTempo(137),
    loop: { enabled: true, start: 0, end: 0.25 },
  });
  // 進んだ拍 = 52,550,001 × 137 / (60 × 48,000)。範囲の長さ (1/4 拍 = 720,000 / 2,880,000) で割った余り。
  const exact = ((LAST_FRAME * 137) % 720_000) / 2_880_000;
  expect(positionAt(looped, LAST_FRAME / 48).beats).toBeCloseTo(exact, 6);
});

test("a correction applies to the same state of the same document, unless it was read earlier", () => {
  const before = view({ sequence: "7", playhead: playhead({ beats: 1, at_ms: 50, pending: true }) });
  const after = playhead({ beats: 6, rolling: true, at_ms: 60 });
  const change = { document: before.document, sequence: "7", playhead: after };
  expect(corrected(before, change).playhead).toBe(after);
  expect(corrected(before, null)).toBe(before);
  expect(corrected(before, { ...change, sequence: "8" })).toBe(before);
  expect(corrected(before, { ...change, document: "00000000000000a1.9" })).toBe(before);
  expect(corrected(before, { ...change, playhead: { ...after, at_ms: 49 } })).toBe(before);
});

test("the seconds played go on from the received ones, through a loop, whatever the tempo", () => {
  const playing = playhead({ beats: 2, rolling: true, played_seconds: 10, at_ms: 0 });
  expect(positionAt(anchor({ playhead: playing }), 1500).played).toBeCloseTo(10.5);
  expect(positionAt(anchor({ playhead: playing, tempo: songTempo(60) }), 1500).played).toBeCloseTo(10.5);
  const loop = { enabled: true, start: 0, end: 4 };
  const wrapped = positionAt(anchor({ playhead: playing, loop }), 3000);
  expect(wrapped.beats).toBeLessThan(wrapped.unwrapped);
  expect(wrapped.played).toBeCloseTo(12);
});

test("the seconds played stand still with the song, and start again from nothing after a count-in", () => {
  const stopped = playhead({ rolling: false, played_seconds: 7, at_ms: 0 });
  expect(positionAt(anchor({ playhead: stopped }), 9000).played).toBe(7);
  // 120 BPM の 3 拍は 1.5 秒。
  const counting = anchor({ playhead: { ...stopped, count_in_left: 3 } });
  expect(positionAt(counting, 2499).played).toBe(7);
  expect(positionAt(counting, 3000).played).toBeCloseTo(0.5);
});

/** `beats` 拍めから動き出す前に、あと 1 拍を数えている位置。 */
const counting = (beats: number) => playhead({ beats, rolling: false, count_in_left: 1, at_ms: 77 });

test("the position, the count-in and the seconds played go over a change of tempo", () => {
  // 3 拍めで 120 から 60 BPM へ。
  const tempo = songTempo(120, [{ at: 3, bpm: 60 }]);
  const playing = playhead({ beats: 2, rolling: true, at_ms: 77, played_seconds: 10 });
  expect(positionAt(anchor({ tempo, playhead: playing }), 2000)).toEqual({
    beats: 3.5,
    unwrapped: 3.5,
    played: 11,
    countingIn: false,
  });
  // 数えるのは、曲が動き出すところのテンポで。
  expect(positionAt(anchor({ tempo, playhead: counting(2) }), 1600).beats).toBeCloseTo(2.2, 10);
  expect(positionAt(anchor({ tempo, playhead: counting(3) }), 1900).countingIn).toBe(true);
  expect(positionAt(anchor({ tempo, playhead: counting(3) }), 2500).beats).toBeCloseTo(3.5, 10);
});
