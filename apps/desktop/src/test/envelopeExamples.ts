import type { Command } from "../types";

/** エンベロープの Command の例。`-` で始まる値だけが、`--` のうしろに行く (点は拍から始まる)。 */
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
  { type: "envelope_arm", armed: true },
  { type: "envelope_resume", scope: { type: "all" } },
  { type: "envelope_resume", scope: { type: "track", track: { id: 7 } } },
  {
    type: "envelope_resume",
    scope: {
      type: "value",
      track: { id: 7 },
      target: { type: "device_param", device: { id: 12 }, param: "cutoff_hz" },
    },
  },
];
