// 画面の下に出る行の例のうち、クリップのもの (src/test/cliExamples.ts が並べる)。
import { RACK_EXAMPLES } from "./rackExamples";
import { SONG_EXAMPLES } from "./songExamples";
import type { Command } from "../types";

/** オーディオクリップと、クリップを移す・写す・複製する操作。 */
export const CLIP_EXAMPLES: Command[] = [
  { type: "audio_track_add", name: "Loops" },
  { type: "clip_set_audio", track: { id: 7 }, scene: { id: 9 }, asset: { id: 40 }, name: null },
  { type: "clip_set_audio", track: 1, scene: 2, asset: 3, name: "-Break 1" },
  { type: "clip_set_region", track: { id: 7 }, scene: { clip: 9 }, start: 0, end: 48000 },
  { type: "clip_set_start", track: 1, scene: { clip: 9 }, frame: 1200 },
  { type: "clip_set_loop", track: 1, scene: 2, start: 100, end: 24000 },
  { type: "clip_set_loop_enabled", track: 1, scene: { clip: 9 }, enabled: true },
  { type: "clip_set_sound", track: { id: 7 }, scene: { clip: 9 }, param: "transpose", value: -12.5 },
  { type: "clip_set_sound", track: 1, scene: 2, param: "fade_in_ms", value: 3.5 },
  { type: "clip_move", track: { id: 7 }, scene: { clip: 9 }, to_track: { id: 8 }, to_scene: { id: 3 } },
  { type: "clip_move", track: 1, scene: 2, to_track: 3, to_scene: 4 },
  { type: "clip_copy", track: { id: 7 }, scene: { clip: 9 }, to_track: { id: 7 }, to_scene: { id: 3 } },
  { type: "clip_duplicate", track: { id: 7 }, scene: { clip: 9 } },
  ...SONG_EXAMPLES,
  ...RACK_EXAMPLES,
];
