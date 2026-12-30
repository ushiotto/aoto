import type { Command } from "../types";

/** ドラムのパッドの Command の例 (src/logic/cli.test.ts が、CLI の行にして確かめる)。 */
export const PAD_EXAMPLES: Command[] = [
  { type: "device_set_param", track: 1, device: 1, param: "instrument", value: "drums" },
  { type: "pad_add", track: 1, note: 36 },
  { type: "pad_add", track: { id: 7 }, note: 38, asset: { id: 40 }, low: 1, high: 80, name: "-soft kick" },
  { type: "pad_add", track: 1, note: 0, asset: 2, name: "" },
  { type: "pad_remove", track: 1, pad: 3 },
  { type: "pad_remove", track: { id: 7 }, pad: { id: 41 } },
  { type: "pads_clear", track: { id: 7 } },
  { type: "pad_rename", track: 1, pad: { id: 41 }, name: "-12 dB snare" },
  { type: "pad_set_keys", track: 1, pad: 2, note: 127 },
  { type: "pad_set_keys", track: 1, pad: { id: 41 }, note: 40, low: 81, high: 127 },
  { type: "pad_set_sample", track: 1, pad: 2, asset: 1 },
  { type: "pad_set_sample", track: 1, pad: { id: 41 }, asset: null },
  { type: "pad_set_chain", track: 1, pad: 2, chain: 3 },
  { type: "pad_set_chain", track: { id: 7 }, pad: { id: 41 }, chain: { id: 81 } },
  { type: "pad_set_chain", track: 1, pad: 2, chain: null },
  { type: "device_set_param", track: 1, device: { pad: 3 }, param: "pad_pan", value: -0.5 },
  { type: "device_set_param", track: { id: 7 }, device: { pad: { id: 41 } }, param: "pad_choke", value: 1 },
  { type: "device_set_param", track: 1, device: { pad: 1 }, param: "pad_mute", value: "enabled" },
  { type: "device_set_param", track: 1, device: { pad: 1 }, param: "smp_start", value: 0.25 },
];
