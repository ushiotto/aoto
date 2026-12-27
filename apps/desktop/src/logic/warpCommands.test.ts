// ワープの操作: 打った数の読み方と、見ていた音の、見ていたマーカーにだけ届くこと。
import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { AT, MARKERS as M, REFS, warpSong } from "../test/warpFixtures";
import type { WarpMarker } from "../types";
import { commandsOf, type Action } from "./action";
import { addMarker, removeMarker, scaleWarp, setWarpBars, setWarpTempo, toggleWarp, typeBeat } from "./warpCommands";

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

test("a marker is named by the number it has when the request is sent, and not at all when it is gone", () => {
  const remove = removeMarker(AT, M[2]);
  expect(sent(remove)).toEqual([{ type: "warp_marker_remove", ...REFS, marker: 3 }]);
  expect(sent(remove, warpSong([M[0], M[2]]))).toEqual([{ type: "warp_marker_remove", ...REFS, marker: 2 }]);
  expect(sent(remove, warpSong([M[0], M[1]]))).toEqual([]);
  expect(sent(remove, warpSong([M[0], M[1], { frame: 48_000, beat: 3 }]))).toEqual([]);
  expect(addMarker(AT, 12)).toEqual({ type: "warp_marker_add", ...REFS, frame: 12, beat: null });
});

const moveOf = (seen: WarpMarker, text: string) => typeBeat(AT, seen, text)?.move ?? null;

test("a typed beat moves the beat and keeps the place, also to 0 and below", () => {
  const typed = (text: string) => sent(moveOf(M[0], text));
  expect(typed("-0.5")).toEqual([{ type: "warp_marker_move", ...REFS, marker: 1, frame: 0, beat: -0.5 }]);
  expect(typeBeat(AT, M[1], " 0 ")?.next).toEqual({ frame: 24_000, beat: 0 });
  expect(sent(moveOf(M[1], " 0 "))).toEqual([{ type: "warp_marker_move", ...REFS, marker: 2, frame: 24_000, beat: 0 }]);
  for (const text of ["", "two", "0", " 0 ", "Infinity"]) expect(typed(text)).toBeNull();
});
