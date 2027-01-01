import type {
  AssetSource,
  Command,
  Expected,
  LfoRate,
  NewNote,
  OutlinePart,
  Request,
  ResumeScope,
  SliceOrder,
} from "../types";
import {
  bouncePlaces,
  bounceWords,
  importLine,
  midiFileLine,
  partLine,
  severalLine,
  sliceLine,
  tableLine,
} from "./cliBounce";
import { exportWords } from "./cliExport";
import { isLibraryRequest, libraryLine } from "./cliLibrary";
import { liveLine, optionWords } from "./cliLine";
import { isRecordingRequest, recordingLine } from "./cliRecording";
import { argument, audioWords, touchWords } from "./cliWords";
import { envelopeText, pointText, sourceText, targetText } from "./mapWords";
import { byteWords, inputWords } from "./midi";
import { flagWords, wordsOf } from "./cliOrder";

/** 音声ファイルの中身 (`asset_add` / `asset_replace` の `source`) は、CLI では 5 つの引数。 */
const sourceWords = ({ name, content, channels, sample_rate: rate, frames }: AssetSource) => ({
  name: [name],
  content: [`sha256:${content.sha256}:${content.bytes}`],
  channels: [String(channels)],
  sample_rate: [String(rate)],
  frames: [String(frames)],
});

/** エンベロープに戻すもの (`envelope_resume` の `scope`): すべてなら、何も書かない。 */
const scopeWords = (scope: ResumeScope) => ({
  track: scope.type === "all" ? [] : [argument(scope.track)],
  target: scope.type === "value" ? [envelopeText(scope.target)] : [],
});

/** LFO の速さ: 1 周の拍数か、1 秒に回る数 (`0.5hz`)。 */
const rateText = (rate: LfoRate): string => ("hz" in rate ? `${rate.hz}hz` : String(rate.beats));

/** 足すノート 1 つ (`60:0:0.5:100`)。 */
const noteText = ({ pitch, start, length, velocity }: NewNote): string => [pitch, start, length, velocity].join(":");

/** 項目 1 つだけでは書き方が決まらない引数 (音声ファイルの中身、エンベロープの先と点、MIDI の割り当ての出どころ・先)。 */
function compound(command: Command): Readonly<Record<string, readonly string[]>> {
  if (command.type === "envelope_resume") return scopeWords(command.scope);
  if ("target" in command && "scene" in command) {
    const target = [envelopeText(command.target)];
    if (command.type === "envelope_set") return { target, points: command.points.map((point) => pointText(point)) };
    return command.type === "envelope_set_point" ? { target, point: [pointText(command.point)] } : { target };
  }
  if (command.type === "notes_add") return { notes: command.notes.map((note) => noteText(note)) };
  if (command.type === "lfo_set_depth" || command.type === "lfo_clear_target")
    return { target: [envelopeText(command.target)] };
  if (command.type === "lfo_add" || command.type === "lfo_set_rate") return { rate: [rateText(command.rate)] };
  if (command.type === "asset_add" || command.type === "asset_replace") return sourceWords(command.source);
  if (command.type === "mapping_add")
    return { source: [sourceText(command.source)], target: [targetText(command.target)] };
  return command.type === "mapping_set_source" ? { source: [sourceText(command.source)] } : {};
}

/** 波形の絵の、尋ねる範囲。書かなければ、全体。 */
const partWords = (part: OutlinePart | undefined): string[] =>
  part === undefined ? [] : [`--start=${part.start}`, `--end=${part.end}`, `--points=${part.points}`];

/**
 * GUI の操作を、起動中のアプリに対してそのまま再現する CLI の行を返す (画面下部に表示する)。
 * `gesture` は、つまみを続けて動かしたときの合言葉 (src/logic/gesture.ts)。
 */
export function toCli(command: Command, expected: Expected = {}, gesture?: string): string {
  const fields: Record<string, unknown> = command;
  const words = compound(command);
  return liveLine(
    command.type.replaceAll("_", "-"),
    // null と、省いた項目は「指定しない」: 引数ごと書かない (`clip-set-launch-quantize` の境界。省くと、曲の設定に従う)。
    wordsOf(command.type).flatMap(
      (field) => words[field] ?? ((fields[field] ?? null) === null ? [] : [argument(fields[field])]),
    ),
    optionWords(expected, gesture),
    flagWords(command),
  );
}

/** 確かめたうえで置き換える版の指紋 (CLI では `sha256:<16 進 64 桁>:<バイト数>`)。 */
function overwriteWords(seen: Extract<Request, { op: "save" }>["overwrite"]): string[] {
  return seen === undefined ? [] : ["--overwrite", `sha256:${seen.sha256}:${seen.bytes}`];
}

/** ドラムのパッドを鳴らす行。 */
const padLine = (hit: Extract<Request, { velocity: number }>): string =>
  liveLine("pad-play", [argument(hit.track), argument(hit.pad)], optionWords(hit), [`--velocity=${hit.velocity}`]);

const kitLine = (
  request: Extract<Request, { velocity: number } | { order: SliceOrder } | { op: "clip_hear" }>,
): string => {
  if (request.op === "pad_play") return padLine(request);
  return request.op === "clip_hear" ? partLine(request) : sliceLine(request);
};

/** 表示・新規・開く・保存・音声の設定も含めて、操作をそのまま再現する CLI の行を返す。 */
export function requestToCli(request: Request): string {
  if (isLibraryRequest(request)) return libraryLine(request);
  if (isRecordingRequest(request)) return recordingLine(request);
  if (request.op === "pad_play" || request.op === "clip_slice" || request.op === "clip_hear") return kitLine(request);
  switch (request.op) {
    case "dispatch":
      return toCli(request.command, request, request.gesture);
    case "batch":
      // まとめて実行するコマンドは、依頼と同じ形の JSON で渡す (`aoto batch '[{"type":"tempo_set","bpm":120}]'`)。
      return liveLine(request.op, [JSON.stringify(request.commands)], optionWords(request, request.gesture));
    case "touch":
      return liveLine(request.op, touchWords(request), optionWords(request, request.gesture));
    case "show":
    case "audio_status":
    case "audio_devices":
    case "audio_restart":
    case "meters":
    case "meter_reset":
    case "midi_status":
    case "asset_verify":
    case "asset_unused":
      return liveLine(request.op.replaceAll("_", "-"), []);
    case "audio_set":
      return liveLine("audio-set", [], audioWords(request));
    case "midi_set":
      return liveLine("midi-set", inputWords(request.inputs));
    case "midi_send":
      return liveLine("midi-send", byteWords(request.bytes));
    case "midi_learn":
      return liveLine(
        "midi-learn",
        [request.target === null ? "off" : targetText(request.target)],
        [...(request.only === undefined ? [] : ["--only", String(request.only)]), ...optionWords(request)],
      );
    case "new":
    case "asset_purge":
      return liveLine(request.op.replaceAll("_", "-"), [], optionWords(request));
    case "open":
      return liveLine(request.op, [request.path], optionWords(request));
    case "save":
      return liveLine(
        request.op,
        request.path === null ? [] : [request.path],
        optionWords(request),
        overwriteWords(request.overwrite),
      );
    case "recover":
      return liveLine(request.op, [request.journal], optionWords(request), request.force === true ? ["--force"] : []);
    case "asset_import":
      return importLine(request);
    case "assets_import":
      return severalLine(request);
    case "midi_read":
    case "midi_import":
    case "midi_export":
      return midiFileLine(request);
    case "asset_locate":
      return liveLine(
        "asset-locate",
        [argument(request.asset), request.path],
        optionWords(request),
        request.replace === true ? ["--replace"] : [],
      );
    case "bounce":
      return liveLine("bounce", bouncePlaces(request.order), optionWords(request), bounceWords(request.order));
    case "table_cut":
      return tableLine(request);
    case "export":
      return liveLine("render", [request.order.out], [], exportWords(request.order));
    case "job_cancel":
    case "job_status":
      return liveLine(request.op.replaceAll("_", "-"), request.job === undefined ? [] : [request.job]);
    case "clip_detail":
      return liveLine("clip-detail", [argument(request.track), argument(request.scene)]);
    case "clip_tempo":
      return liveLine("clip-tempo", [argument(request.track), argument(request.scene)]);
    case "line_detail":
      return liveLine("line-detail", [argument(request.track), envelopeText(request.target)]);
    case "sample_outline":
      return liveLine("sample-outline", [argument(request.asset)], partWords(request.part));
    case "table_outline":
      return liveLine("table-outline", [argument(request.asset)]);
    case "asset_restore":
      return liveLine("asset-restore", request.folder === undefined ? [] : [request.folder], optionWords(request));
    case "asset_collect":
      return liveLine("asset-collect", [request.folder], optionWords(request));
    case "recovery_discard":
      return liveLine("recovery-discard", [request.journal], optionWords(request));
    case "quit":
      // 捨てると書いた依頼だけが、保存していない変更を捨てる (`--discard`)。
      return liveLine(request.op, [], optionWords(request), request.discard ? ["--discard"] : []);
    default:
      return request satisfies never;
  }
}

/** パスの最後の部分 (ファイル名)。 */
export function fileName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}
