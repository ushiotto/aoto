// ワープの操作: 打った数の読み方と、見ていた音の、見ていたマーカーにだけ届くこと。
import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { present } from "../test/present";
import { AT, MARKERS as M, REFS, warpSong } from "../test/warpFixtures";
import type { WarpMarker } from "../types";
import { commandsOf, type Action } from "./action";
import { createTrail } from "./markerTrail";
import {
  addMarker,
  hopMarker,
  removeMarker,
  scaleWarp,
  setBeat,
  setWarpBars,
  setWarpTempo,
  stepMarker,
  toggleWarp,
  typedBeat,
  type SeenMarker,
} from "./warpCommands";

const sent = (action: Action | null, now = warpSong()) => (action === null ? null : commandsOf(action, now));

test("the numbers typed become the tempo or the bars, and what is not a number above 0 sends nothing", () => {
  expect(setWarpTempo(AT, " 174.5 ")).toEqual({ type: "clip_set_warp_tempo", ...REFS, bpm: 174.5 });
  expect(setWarpBars(AT, "2")).toEqual({ type: "clip_set_warp_bars", ...REFS, bars: 2 });
  for (const typed of ["", " ", "x", "0", "-1", "Infinity"]) {
    expect(setWarpTempo(AT, typed)).toBeNull();
    expect(setWarpBars(AT, typed)).toBeNull();
  }
  expect(scaleWarp(AT, "halve")).toEqual({ type: "clip_scale_warp", ...REFS, by: "halve" });
});

test("warp is turned from what it is when it is sent, and only for the sound that was seen", () => {
  expect(sent(toggleWarp(AT))).toEqual([{ type: "clip_set_warp", ...REFS, enabled: false }]);
  expect(sent(toggleWarp(AT), warpSong(M, false))).toEqual([{ type: "clip_set_warp", ...REFS, enabled: true }]);
  expect(sent(toggleWarp(AT), warpSong(null))).toEqual([]);
  const other = { ...BREAK, source: { ...BREAK.source, content: { bytes: 1, sha256: "b" } } };
  expect(sent(toggleWarp(AT), warpSong(M, true, other))).toEqual([]);
});

const seen = (marker: WarpMarker, hits: readonly number[] = []): SeenMarker => ({
  at: AT,
  source: BREAK.source,
  marker,
  trail: createTrail(),
  hits,
  known: { start: 0, end: 48_000 },
});
const move = (marker: number, frame: number, beat: number) => [
  { type: "warp_marker_move", ...REFS, marker, frame, beat },
];

test("a marker is named by the number it has when the request is sent, and not at all when it is gone", () => {
  const remove = removeMarker(seen(M[2]));
  expect(sent(remove)).toEqual([{ type: "warp_marker_remove", ...REFS, marker: 3 }]);
  expect(sent(remove, warpSong([M[0], M[2]]))).toEqual([{ type: "warp_marker_remove", ...REFS, marker: 2 }]);
  expect(sent(remove, warpSong([M[0], M[1]]))).toEqual([]);
  expect(sent(remove, warpSong([M[0], M[1], { frame: 48_000, beat: 3 }]))).toEqual([]);
});

test("a marker is added only where there is none yet, to the sound that was seen, while warp is on", () => {
  expect(sent(addMarker(AT, 12))).toEqual([{ type: "warp_marker_add", ...REFS, frame: 12, beat: null }]);
  expect(sent(addMarker(AT, 24_000))).toEqual([]);
  expect(sent(addMarker(AT, 12), warpSong(M, false))).toEqual([]);
  expect(sent(addMarker({ ...AT, sound: "x" }, 12))).toEqual([]);
});

test("a typed beat moves the beat and keeps the place, also to 0 and below", () => {
  expect(typedBeat(M[0], "-0.5")).toBe(-0.5);
  expect(typedBeat(M[1], " 0 ")).toBe(0);
  for (const text of ["", "two", "0", " 0 ", "Infinity"]) expect(typedBeat(M[0], text)).toBeNull();
  expect(sent(setBeat(seen(M[1]), 0))).toEqual(move(2, 24_000, 0));
  expect(sent(setBeat(seen({ frame: 24_000, beat: 1.5 }), 0))).toEqual([]);
});

test("a step goes on from where the one before it ends, by the rate of the sound, and stops at the end of the room", () => {
  const second = seen(M[1]);
  const step = stepMarker(second, 1, false);
  expect(sent(step)).toEqual(move(2, 24_480, 1));
  // 作ってみただけでは、行き先は、まだ自分のものではない。
  expect(sent(stepMarker(second, 1, true), warpSong([M[0], { frame: 24_480, beat: 1 }, M[2]]))).toEqual([]);
  step.sent?.(warpSong(), present(sent(step)?.[0]));
  // 前の 1 歩が通ったあとの並びでも、同じマーカー。
  const stepped = warpSong([M[0], { frame: 24_480, beat: 1 }, M[2]]);
  expect(sent(stepMarker(second, 1, true), stepped)).toEqual(move(2, 24_528, 1));
  // ほかのだれかが動かしたものには、届かない。
  expect(sent(stepMarker(second, 1, true), warpSong([M[0], { frame: 25_000, beat: 1 }, M[2]]))).toEqual([]);
  const slow = { ...second, source: { ...BREAK.source, sample_rate: 44_100 } };
  expect(sent(stepMarker(slow, -1, true))).toEqual(move(2, 23_956, 1));
  // 37.8 フレームは、近いほうへ。
  const odd = { ...second, source: { ...BREAK.source, sample_rate: 37_800 } };
  expect(sent(stepMarker(odd, 1, true))).toEqual(move(2, 24_038, 1));
  expect(sent(stepMarker(seen(M[0]), -1, false))).toEqual([]);
  const near = { frame: 45_000, beat: 1 };
  expect(sent(stepMarker(seen(near), 1, false), warpSong([M[0], near, M[2]]))).toEqual(move(2, 45_117, 1));
});

test("a hop goes to the next hit, and nowhere when there is none in the room", () => {
  const second = seen(M[1], [100, 24_000, 30_000]);
  expect(sent(hopMarker(second, 1))).toEqual(move(2, 30_000, 1));
  expect(sent(hopMarker(second, -1))).toEqual([]);
});

test("a hop goes only where no hit can be missing between", () => {
  const known = { start: 20_000, end: 30_000 };
  const from = (marker: WarpMarker, hits: readonly number[]) => ({ ...seen(marker, hits), known });
  expect(sent(hopMarker(from(M[1], [26_000]), 1), warpSong())).toEqual(move(2, 26_000, 1));
  expect(sent(hopMarker(from(M[1], [31_000]), 1), warpSong())).toEqual([]);
  expect(sent(hopMarker(from(M[1], [10_000]), -1), warpSong())).toEqual([]);
  // 見ている範囲の外で選ばれているマーカー: 手前に抜けがあるかもしれない。
  expect(sent(hopMarker(seen(M[2], [28_000]), -1), warpSong())).toEqual(move(3, 28_000, 2));
  expect(sent(hopMarker(from(M[2], [28_000]), -1), warpSong())).toEqual([]);
});
