import type { Command } from "../types";

/** エンベロープと LFO の Command の例。`-` で始まる値だけが、`--` のうしろに行く (点は拍から始まる)。 */
export const ENVELOPE_EXAMPLES: Command[] = [
  {
    type: "envelope_set",
    track: { id: 7 },
    scene: { clip: 9 },
    target: { type: "device_param", device: { id: 12 }, param: "cutoff_hz" },
    points: [
      { beat: 0, value: 200, shape: "linear" },
      { beat: 2.5, value: 8000.5, shape: "hold" },
    ],
  },
  {
    type: "envelope_set_point",
    track: 1,
    scene: 2,
    target: { type: "device_param", device: 4, param: "filter" },
    point: { beat: 1, value: "lowpass", shape: "hold" },
  },
  {
    type: "envelope_move_point",
    track: { id: 7 },
    scene: { clip: 9 },
    target: { type: "track_mix", param: "volume_db" },
    point: 2,
    beat: 1.25,
    value: -6.5,
  },
  {
    type: "envelope_remove_point",
    track: { id: 7 },
    scene: { clip: 9 },
    target: { type: "send_level", to: { id: 20 } },
    point: 1,
  },
  { type: "envelope_clear", track: 1, scene: 2, target: { type: "send_level", to: 3 } },
  {
    type: "envelope_move_point",
    track: "master",
    scene: "song",
    target: { type: "macro", macro: { id: 32 } },
    point: 1,
    beat: 8,
    value: 0.25,
  },
  { type: "envelope_arm", armed: true },
  { type: "lfo_add", track: { id: 7 }, shape: "saw_down", rate: { beats: 0.25 } },
  { type: "lfo_remove", track: { id: 7 }, lfo: { id: 30 } },
  { type: "lfo_set_shape", track: 1, lfo: 2, shape: "sample_hold" },
  { type: "lfo_set_rate", track: { id: 7 }, lfo: { id: 30 }, rate: { hz: 0.5 } },
  { type: "lfo_set_start", track: { id: 7 }, lfo: { id: 30 }, start: "note" },
  { type: "lfo_set_phase", track: { id: 7 }, lfo: { id: 30 }, phase: 0.75 },
  { type: "lfo_set_seed", track: { id: 7 }, lfo: { id: 30 }, seed: 12_345 },
  {
    type: "lfo_set_depth",
    track: { id: 7 },
    lfo: { id: 30 },
    target: { type: "device_param", device: { id: 12 }, param: "cutoff_hz" },
    depth: -0.25,
  },
  { type: "lfo_clear_target", track: 1, lfo: 1, target: { type: "send_level", to: 3 } },
  { type: "envelope_resume", scope: { type: "all" } },
  { type: "envelope_resume", scope: { type: "track", track: { id: 7 } } },
  {
    type: "envelope_resume",
    scope: { type: "value", track: { id: 7 }, target: { type: "macro", macro: { id: 32 } } },
  },
  {
    type: "envelope_resume",
    scope: {
      type: "value",
      track: { id: 7 },
      target: { type: "device_param", device: { id: 12 }, param: "cutoff_hz" },
    },
  },
];
