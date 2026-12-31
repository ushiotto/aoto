// 画面の下に出る行の例のうち、曲の配置のもの (src/logic/cli.test.ts)。
import type { Command } from "../types";

/** 曲の配置。 */
export const SONG_EXAMPLES: Command[] = [
  { type: "arrange_add", track: 1, scene: 1, start: 0, length: null },
  { type: "arrange_add", track: { id: 7 }, scene: { clip: 8 }, start: { bar: 5, beat: 1, tick: 0 }, length: 16.5 },
  { type: "arrange_add", track: 1, scene: 1, start: -1, length: -2 },
  { type: "arrange_remove", track: 1, placement: 2 },
  { type: "arrange_move", track: 1, placement: { clip: 40 }, start: 8.25, to_track: null },
  { type: "arrange_move", track: 1, placement: 2, start: 8, to_track: 3 },
  { type: "arrange_move", track: 1, placement: 2, start: 8, to_track: { id: 7 } },
  { type: "arrange_trim", track: 1, placement: 2, start: 7, end: { bar: 9, beat: 1, tick: 0 } },
  { type: "arrange_split", track: 1, placement: 2, at: 12 },
  { type: "arrange_duplicate", track: 1, placement: 2, at: null },
  { type: "arrange_duplicate", track: { id: 7 }, placement: { clip: 40 }, at: { bar: 9, beat: 1, tick: 0 } },
  { type: "arrange_offset", track: 1, placement: 2, beats: 1.5 },
  { type: "arrange_fade", track: 1, placement: 2, fade_in: 1.5, fade_out: null },
  { type: "arrange_fade", track: { id: 7 }, placement: { clip: 40 }, fade_in: null, fade_out: 0.25 },
  { type: "arrange_fade", track: 1, placement: 2, fade_in: 0, fade_out: 2 },
  { type: "arrange_insert_time", at: 16, length: 8.5 },
  { type: "arrange_insert_time", at: { bar: 9, beat: 1, tick: 0 }, length: 4 },
  { type: "arrange_delete_time", start: 16, end: { bar: 9, beat: 1, tick: 0 } },
  { type: "placements_move", placements: [{ clip: 17 }, { clip: 21 }], beats: -4.5, tracks: 1 },
  { type: "placements_copy", placements: "all", beats: 32, tracks: 0 },
  { type: "placements_remove", placements: [{ clip: 17 }] },
  { type: "arrange_scene", scene: 1, start: 0, length: null, rests: false },
  { type: "arrange_return", track: null, now: false },
  { type: "arrange_return", track: null, now: true },
  { type: "arrange_return", track: { id: 7 }, now: true },
  { type: "arrange_scene", scene: { id: 9 }, start: { bar: 5, beat: 1, tick: 0 }, length: 6.5, rests: true },
];
