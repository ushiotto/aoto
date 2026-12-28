import type { Command } from "../types";

/** ラックの Command の例 (src/logic/cli.test.ts が、CLI の行にして確かめる)。 */
export const RACK_EXAMPLES: Command[] = [
  { type: "rack_group", track: 1, first: 2, last: 4 },
  { type: "rack_group", track: "master", first: { id: 8 }, last: { id: 9 } },
  { type: "rack_ungroup", track: 1, rack: 2 },
  { type: "rack_remove", track: "master", rack: { id: 30 } },
  { type: "rack_chain_add", track: 1, rack: 1, name: null },
  { type: "rack_chain_add", track: { id: 7 }, rack: { id: 30 }, name: "Wet side" },
  { type: "rack_chain_remove", track: 1, rack: 1, chain: 2 },
  { type: "rack_chain_rename", track: 1, rack: 1, chain: { id: 31 }, name: "-6 dB Dry" },
  { type: "rack_chain_set_gain", track: 1, rack: 1, chain: 2, gain_db: -6.5 },
  { type: "rack_chain_set_mute", track: 1, rack: 1, chain: 2, muted: false },
];
