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
  // 置く先のチェーン。書かないこと (いまのチェーンのまま) と、外へ出す "none" は、違う行になる。
  { type: "device_insert", track: 1, position: 4, kind: "eq", chain: { rack: 1, chain: 2 } },
  { type: "device_insert", track: 1, position: 4, kind: "eq", chain: "none" },
  { type: "device_move", track: 1, device: 3, position: 4 },
  { type: "device_move", track: 1, device: 3, position: 4, chain: "none" },
  {
    type: "device_move",
    track: "master",
    device: { id: 8 },
    position: 2,
    chain: { rack: { id: 30 }, chain: { id: 31 } },
  },
];
