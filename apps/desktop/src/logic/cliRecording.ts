// 録音 (入力とテイク、演奏を曲に) の依頼の、CLI の行。
import type { Request, SlotRef } from "../types";
import { liveLine, optionWords } from "./cliLine";
import { argument } from "./cliWords";

type Named = `record_${string}` | `take_${string}` | `song_record_${string}` | "monitor_listen";
export type RecordingRequest = Extract<Request, { op: Named }>;

export const isRecordingRequest = (request: Request): request is RecordingRequest =>
  /^(record_|take_|song_record_|monitor_listen$)/u.test(request.op);

const placeWords = (slot: SlotRef): string[] => [argument(slot.track), argument(slot.scene)];

/** 弾いた音を寄せる格子。 */
const gridWords = ({ quantize }: Extract<Request, { op: "record_start" }>): string[] =>
  quantize === undefined ? [] : ["--quantize", quantize];

/** 見ていた番号。聞き始める・やめる依頼が、追い越されていないかを確かめる。 */
const turnWords = (turn: number | undefined): string[] => (turn === undefined ? [] : [`--turn ${turn}`]);

export function recordingLine(request: RecordingRequest): string {
  switch (request.op) {
    case "record_start":
      return liveLine("record-start", placeWords(request.slot), [...gridWords(request), ...optionWords(request)]);
    case "record_stop":
      return liveLine("record-stop", request.take === undefined ? [] : [request.take], optionWords(request));
    case "song_record_start":
      return liveLine("song-record-start", [], optionWords(request));
    case "song_record_stop":
    case "song_record_cancel":
      return liveLine(
        request.op.replaceAll("_", "-"),
        request.turn === undefined ? [] : [String(request.turn)],
        optionWords(request),
      );
    case "monitor_listen":
      return liveLine("monitor-listen", [String(request.listening)], optionWords(request), turnWords(request.turn));
    case "take_list":
      return liveLine("take-list", []);
    case "take_status":
      return liveLine("take-status", [request.take]);
    case "take_recover":
      return liveLine(
        "take-recover",
        [request.take, ...placeWords(request.slot)],
        [...(request.lap === undefined ? [] : ["--lap", String(request.lap)]), ...optionWords(request)],
      );
    case "take_discard":
      return liveLine("take-discard", [request.take], optionWords(request));
    default:
      return request satisfies never;
  }
}
