import type { Command } from "../types";

/** トラックの名前と並びの、画面の下に出る行の例 (src/logic/cli.test.ts)。 */
export const TRACK_EXAMPLES: Command[] = [
  { type: "track_remove", track: 2 },
  { type: "track_rename", track: 3, name: "-12 dB キック" },
  { type: "track_move", track: { id: 7 }, position: 1 },
  { type: "track_move", track: 3, position: 2 },
  { type: "track_duplicate", track: { id: 7 } },
];
