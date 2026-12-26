// デバイスのチェーンのコマンドの例。`cliExamples.ts` と同じ使い方。
import type { Command } from "../types";

/** デバイスの並び (CLI だけ。画面の外から来たものを、画面の下に出す)。種類のすべて。 */
export const DEVICE_CHAIN_EXAMPLES: Command[] = [
  { type: "device_insert", track: 1, position: 2, kind: "drive" },
  { type: "device_insert", track: 1, position: 3, kind: "crush" },
  { type: "device_insert", track: { id: 7 }, position: 6, kind: "filter" },
  { type: "device_insert", track: 2, position: 2, kind: "gain" },
  { type: "device_insert", track: 2, position: 1, kind: "instrument" },
  { type: "device_remove", track: 1, device: 3 },
  { type: "device_remove", track: 1, device: { id: 21 } },
  { type: "device_move", track: 1, device: 5, position: 2 },
  { type: "device_move", track: 1, device: { id: 21 }, position: 6 },
  { type: "device_insert", track: 1, position: 2, kind: "compressor" },
  { type: "device_insert", track: 2, position: 2, kind: "limiter" },
  { type: "device_insert", track: 1, position: 1, kind: "scale" },
  { type: "device_insert", track: { id: 7 }, position: 1, kind: "chord" },
  { type: "device_insert", track: 2, position: 2, kind: "arpeggiator" },
  { type: "device_set_param", track: 1, device: 1, param: "scale_root", value: "f#" },
  { type: "device_set_param", track: 1, device: 1, param: "scale_transpose", value: -12 },
  { type: "device_set_param", track: { id: 7 }, device: { id: 21 }, param: "arp_rate", value: "1/16t" },
  { type: "device_insert", track: "master", position: 1, kind: "limiter" },
  { type: "device_set_param", track: "master", device: 1, param: "lim_ceiling_db", value: -1 },
  { type: "device_set_key", track: { id: 7 }, device: { id: 21 }, source: { id: 9 } },
  { type: "device_set_key", track: 1, device: 2, source: 3 },
  { type: "device_set_key", track: 1, device: 2, source: null },
  { type: "device_set_bypass", track: 1, device: 4, bypassed: true },
  { type: "device_set_bypass", track: 1, device: { id: 21 }, bypassed: false },
];
