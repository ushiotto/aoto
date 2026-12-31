// 録音の依頼の例 (src/test/cliExamples.ts の続き)。
import type { Request } from "../types";

const TAKE = "9f3c2a1b00e4d571.2";
const SEEN = { expected_document: "9f3c2a1b00e4d571.0", expected_revision: 12 } as const;
const SLOT = { track: { id: 90 }, scene: { id: 2 } } as const;

export const RECORDING: Request[] = [
  { op: "record_start", slot: { track: 3, scene: 1 } },
  { op: "record_start", slot: SLOT, ...SEEN },
  { op: "record_start", slot: SLOT, quantize: "1/16t", ...SEEN },
  { op: "monitor_listen", listening: true, turn: 3, expected_document: SEEN.expected_document },
  { op: "monitor_listen", listening: false, ...SEEN },
  { op: "song_record_start", expected_document: "9f3c2a1b00e4d571.2" },
  { op: "song_record_stop", turn: 2, expected_document: "9f3c2a1b00e4d571.2" },
  { op: "song_record_stop" },
  { op: "song_record_cancel" },
  { op: "song_record_cancel", turn: 2 },
  { op: "record_stop" },
  { op: "record_stop", take: TAKE, ...SEEN },
  { op: "take_status", take: TAKE },
  { op: "take_list" },
  { op: "take_recover", take: TAKE, slot: SLOT, ...SEEN },
  { op: "take_recover", take: TAKE, slot: SLOT, lap: 2, ...SEEN },
  { op: "take_discard", take: TAKE, ...SEEN },
  // 録音に使う入力 (音声の設定)。
  { op: "audio_set", input: { device: { id: "coreaudio:Mic, 2" }, channels: "1/2", offset_frames: -128 } },
  { op: "audio_set", buffer: { frames: 64 }, input: { device: "default" } },
];
