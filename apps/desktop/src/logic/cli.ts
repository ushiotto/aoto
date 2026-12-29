import type {
  AssetSource,
  Command,
  Expected,
  ImportTarget,
  LfoRate,
  NewNote,
  OutlinePart,
  Request,
  ResumeScope,
  SliceOrder,
  SlotRef,
} from "../types";
import { bouncePlaces, bounceWords, sliceLine } from "./cliBounce";
import { exportWords } from "./cliExport";
import { isLibraryRequest, libraryLine } from "./cliLibrary";
import { liveLine, optionWords } from "./cliLine";
import { argument, audioWords, quote, touchWords } from "./cliWords";
import { envelopeText, pointText, sourceText, targetText } from "./mapWords";
import { byteWords, inputWords } from "./midi";
import { flagWords, POSITIONALS } from "./cliOrder";
import type { FileAction } from "./fileRequests";

/**
 * ファイル操作と同じことをする CLI の書き方 (引数の形つき)。ショートカットの一覧 (src/logic/keymap.ts) に出す。
 * 実際に送った依頼の行は、{@link requestToCli} が作る。
 */
export const FILE_CLI: Readonly<Record<FileAction, string>> = {
  new: "aoto --live new",
  open: "aoto --live open <PATH>",
  save: "aoto --live save",
  save_as: "aoto --live save <PATH>",
  close: "aoto --live quit [--discard]",
};

/** 音声ファイルの中身 (`asset_add` / `asset_replace` の `source`) は、CLI では 5 つの引数。 */
const sourceWords = ({ name, content, channels, sample_rate: rate, frames }: AssetSource): string[] => [
  name,
  `sha256:${content.sha256}:${content.bytes}`,
  ...[channels, rate, frames].map(String),
];

/** エンベロープに戻すもの (`envelope_resume` の `scope`): すべてなら、何も書かない。 */
const scopeWords = (scope: ResumeScope): string[] => [
  ...(scope.type === "all" ? [] : [argument(scope.track)]),
  ...(scope.type === "value" ? [envelopeText(scope.target)] : []),
];

/** LFO の速さ: 1 周の拍数か、1 秒に回る数 (`0.5hz`)。 */
const rateText = (rate: LfoRate): string => ("hz" in rate ? `${rate.hz}hz` : String(rate.beats));

/** 足すノート 1 つ (`60:0:0.5:100`)。 */
const noteText = ({ pitch, start, length, velocity }: NewNote): string => [pitch, start, length, velocity].join(":");

/** 項目 1 つだけでは書き方が決まらない引数 (音声ファイルの中身、エンベロープの先と点、MIDI の割り当ての出どころ・先)。 */
function compound(command: Command): Readonly<Record<string, readonly string[]>> {
  if (command.type === "envelope_resume") return { scope: scopeWords(command.scope) };
  if ("target" in command && "scene" in command) {
    const target = [envelopeText(command.target)];
    if (command.type === "envelope_set") return { target, points: command.points.map((point) => pointText(point)) };
    return command.type === "envelope_set_point" ? { target, point: [pointText(command.point)] } : { target };
  }
  if (command.type === "notes_add") return { notes: command.notes.map((note) => noteText(note)) };
  if (command.type === "lfo_set_depth" || command.type === "lfo_clear_target")
    return { target: [envelopeText(command.target)] };
  if (command.type === "lfo_add" || command.type === "lfo_set_rate") return { rate: [rateText(command.rate)] };
  if (command.type === "asset_add" || command.type === "asset_replace") return { source: sourceWords(command.source) };
  if (command.type === "mapping_add")
    return { source: [sourceText(command.source)], target: [targetText(command.target)] };
  return command.type === "mapping_set_source" ? { source: [sourceText(command.source)] } : {};
}

/** 聞き始めるときに見ていた番号。無ければ空。 */
const turnWords = (turn: number | undefined): string[] => (turn === undefined ? [] : [`--turn ${turn}`]);

/** 録音する、またはテイクを戻すスロットの番号。 */
/** 波形の絵の、尋ねる範囲。書かなければ、全体。 */
const partWords = (part: OutlinePart | undefined): string[] =>
  part === undefined ? [] : [`--start=${part.start}`, `--end=${part.end}`, `--points=${part.points}`];
const placeWords = (slot: SlotRef): string[] => [argument(slot.track), argument(slot.scene)];

/** 取り込んだ音の行き先の書き方。無ければ空。 */
function intoWords(into: ImportTarget | undefined): string[] {
  switch (into?.type) {
    case undefined:
      return [];
    case "slot":
      return ["--track", argument(into.track), "--scene", argument(into.scene)];
    case "sampler":
      return ["--sampler", argument(into.track)];
    case "new_audio_track":
      return ["--new-track", "--scene", argument(into.scene)];
    case "pad":
      return ["--drums", argument(into.track), "--pad", argument(into.pad)];
    case "new_pad":
      return ["--drums", argument(into.track), "--note", String(into.note)];
    default:
      return into satisfies never;
  }
}

/**
 * GUI の操作を、起動中のアプリに対してそのまま再現する CLI の行を返す (画面下部に表示する)。
 * `gesture` は、つまみを続けて動かしたときの合言葉 (src/logic/gesture.ts)。
 */
export function toCli(command: Command, expected: Expected = {}, gesture?: string): string {
  const fields: Record<string, unknown> = command;
  const words = compound(command);
  const order: readonly string[] = POSITIONALS[command.type];
  return liveLine(
    command.type.replaceAll("_", "-"),
    // null と、省いた項目は「指定しない」: 引数ごと書かない (`clip-set-launch-quantize` の境界。省くと、曲の設定に従う)。
    order.flatMap((field) => words[field] ?? ((fields[field] ?? null) === null ? [] : [argument(fields[field])])),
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

const kitLine = (request: Extract<Request, { velocity: number } | { order: SliceOrder }>): string =>
  request.op === "pad_play" ? padLine(request) : sliceLine(request);

/** 表示・新規・開く・保存・音声の設定も含めて、操作をそのまま再現する CLI の行を返す。 */
export function requestToCli(request: Request): string {
  if (isLibraryRequest(request)) return libraryLine(request);
  if (request.op === "pad_play" || request.op === "clip_slice") return kitLine(request);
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
    case "midi_status":
    case "asset_verify":
    case "asset_unused":
    case "take_list":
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
      return liveLine(
        "asset-import",
        [request.path],
        [
          ...intoWords(request.into),
          ...(request.seen === undefined ? [] : ["--seen", quote(request.seen)]),
          ...optionWords(request),
        ],
      );
    case "asset_locate":
      return liveLine(
        "asset-locate",
        [argument(request.asset), request.path],
        optionWords(request),
        request.replace === true ? ["--replace"] : [],
      );
    case "bounce":
      return liveLine("bounce", bouncePlaces(request.order), optionWords(request), bounceWords(request.order));
    case "export":
      return liveLine("render", [request.order.out], [], exportWords(request.order));
    case "job_cancel":
    case "job_status":
      return liveLine(request.op.replaceAll("_", "-"), request.job === undefined ? [] : [request.job]);
    case "clip_detail":
      return liveLine("clip-detail", [argument(request.track), argument(request.scene)]);
    case "line_detail":
      return liveLine("line-detail", [argument(request.track), envelopeText(request.target)]);
    case "sample_outline":
      return liveLine("sample-outline", [argument(request.asset)], partWords(request.part));
    case "asset_restore":
      return liveLine("asset-restore", request.folder === undefined ? [] : [request.folder], optionWords(request));
    case "asset_collect":
      return liveLine("asset-collect", [request.folder], optionWords(request));
    case "record_start":
      return liveLine("record-start", placeWords(request.slot), optionWords(request));
    case "monitor_listen":
      return liveLine("monitor-listen", [String(request.listening)], optionWords(request), turnWords(request.turn));
    case "record_stop":
      return liveLine("record-stop", request.take === undefined ? [] : [request.take], optionWords(request));
    case "take_status":
      return liveLine("take-status", [request.take]);
    case "take_recover":
      return liveLine("take-recover", [request.take, ...placeWords(request.slot)], optionWords(request));
    case "take_discard":
      return liveLine("take-discard", [request.take], optionWords(request));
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
