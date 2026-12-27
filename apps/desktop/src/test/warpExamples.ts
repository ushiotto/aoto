import type { Command } from "../types";

/** ワープの Command の例。マーカーの拍は負にもなり、書かなければ、いまの写しの上に打つ。 */
export const WARP_EXAMPLES: Command[] = [
  { type: "clip_set_warp", track: { id: 7 }, scene: { clip: 9 }, enabled: true },
  { type: "clip_set_warp_tempo", track: 1, scene: 2, bpm: 174.5 },
  { type: "clip_set_warp_bars", track: { id: 7 }, scene: { clip: 9 }, bars: 2 },
  { type: "clip_scale_warp", track: 1, scene: 2, by: "halve" },
  { type: "warp_marker_add", track: { id: 7 }, scene: { clip: 9 }, frame: 24000, beat: -1.5 },
  { type: "warp_marker_add", track: 1, scene: 2, frame: 100, beat: null },
  { type: "warp_marker_move", track: 1, scene: 2, marker: 2, frame: 48000, beat: 3.25 },
  { type: "warp_marker_remove", track: 1, scene: 2, marker: 3 },
];
