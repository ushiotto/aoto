import type { Command } from "../types";

/** トラックの名前と並びの、画面の下に出る行の例 (src/logic/cli.test.ts)。 */
export const TRACK_EXAMPLES: Command[] = [
  { type: "track_remove", track: 2 },
  { type: "track_rename", track: 3, name: "-12 dB キック" },
  { type: "track_move", track: { id: 7 }, position: 1 },
  { type: "track_move", track: 3, position: 2 },
  { type: "track_duplicate", track: { id: 7 } },
];

/** ミキサー。 */
export const MIXER_EXAMPLES: Command[] = [
  { type: "track_set_mix", track: 3, param: "volume_db", value: -6.5 },
  { type: "track_set_mix", track: { id: 7 }, param: "pan", value: -0.3 },
  { type: "track_set_mute", track: 2, muted: true },
  { type: "track_set_mute", track: { id: 7 }, muted: false },
  { type: "track_set_off", track: 2, off: true },
  { type: "track_set_off", track: { id: 7 }, off: false },
  { type: "track_set_solo", track: 2, soloed: false },
  { type: "track_set_solo", track: { id: 7 }, soloed: true },
  { type: "track_set_arm", track: 2, armed: true },
  { type: "track_set_monitor", track: 2, monitor: "auto" },
  { type: "track_set_monitor", track: { id: 7 }, monitor: "in" },
  { type: "track_set_arm", track: { id: 7 }, armed: false },
  { type: "master_set_volume", volume_db: -2 },
];
