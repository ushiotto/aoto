import type { AssetSource, AudioChange, Command, Expected, Request } from "../types";
import { sourceText, targetText } from "./mapWords";
import { byteWords, inputWords } from "./midi";
import { POSITIONALS } from "./cliOrder";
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

/** シェルが 1 語として読む形にする。 */
const quote = (word: string) => (/^[\w.+\-/:]+$/u.test(word) ? word : `'${word.replaceAll("'", "'\\''")}'`);

/**
 * 起動中のアプリに対して実行する CLI の行。サブコマンドとその引数を先に書き、`options` (`--expected-revision 12` など) は
 * そのあとに置く: 行は長いので、狭い画面で切れても「何をしたか」が残る (前提は、どの操作にも付く同じ形のもの)。
 * `flags` (`--overwrite` など、その操作だけのもの) は、サブコマンドのすぐ後ろに置く。
 *
 * `-` で始まる引数 (負の数、`-` で始まる名前) は、オプションと読まれないよう、`--` のうしろに置く。`--` のうしろには
 * オプションを書けないので、そのときは「`-` で始まらない引数、オプション、`--`、残りの引数」の順になる
 * (`aoto --live device-set-param id:7 id:12 gain_db --expected-revision 12 -- -3`)。
 */
function liveLine(
  subcommand: string,
  words: readonly string[],
  options: readonly string[] = [],
  flags: readonly string[] = [],
): string {
  const dashed = words.findIndex((word) => word.startsWith("-"));
  const plain = dashed === -1 ? words : words.slice(0, dashed);
  const rest = dashed === -1 ? [] : ["--", ...words.slice(dashed).map((word) => quote(word))];
  return ["aoto", "--live", subcommand, ...flags, ...plain.map((word) => quote(word)), ...options, ...rest].join(" ");
}

/**
 * 引数 1 つを CLI の書き方にする。対象を ID で指す `{ id }` / `{ clip }` は `id:17` / `clip:17`、
 * 小節・拍・tick で書いた位置 `{ bar, beat, tick }` は `3:2:120`、フォローアクションですること `{ type }` はその名前
 * (クリップの名指しは、そのクリップの指し方)、ほかはそのまま。
 */
function argument(value: unknown): string {
  if (typeof value === "object" && value !== null) {
    if ("type" in value) return "clip" in value ? argument(value.clip) : String(value.type);
    if ("id" in value) return `id:${String(value.id)}`;
    if ("clip" in value) return `clip:${String(value.clip)}`;
    if ("bar" in value && "beat" in value && "tick" in value) {
      return `${String(value.bar)}:${String(value.beat)}:${String(value.tick)}`;
    }
  }
  return String(value);
}

/** 音声ファイルの中身 (`asset_add` / `asset_replace` の `source`) は、CLI では 5 つの引数。 */
const sourceWords = ({ name, content, channels, sample_rate: rate, frames }: AssetSource): string[] => [
  name,
  `sha256:${content.sha256}:${content.bytes}`,
  ...[channels, rate, frames].map(String),
];

/** 項目 1 つだけでは書き方が決まらない引数 (音声ファイルの中身と、MIDI の割り当ての出どころ・先)。 */
function compound(command: Command): Readonly<Record<string, readonly string[]>> {
  if (command.type === "asset_add" || command.type === "asset_replace") return { source: sourceWords(command.source) };
  if (command.type === "mapping_add")
    return { source: [sourceText(command.source)], target: [targetText(command.target)] };
  return command.type === "mapping_set_source" ? { source: [sourceText(command.source)] } : {};
}

/**
 * 行に添えるオプション (`--expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 --gesture tempo:12`)。
 * 前提が付いた行は、あとで実行しても、見ていた文書の見ていた状態にしか当たらない (違っていれば CLI が断る)。
 */
function optionWords(expected: Expected, gesture?: string): string[] {
  const { expected_document: document, expected_revision: revision } = expected;
  return [
    ...(document === undefined ? [] : ["--expected-document", quote(document)]),
    ...(revision === undefined ? [] : ["--expected-revision", String(revision)]),
    ...(gesture === undefined ? [] : ["--gesture", quote(gesture)]),
  ];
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
    // null は「指定しない」: 引数ごと書かない (`clip-set-launch-quantize` の境界。省くと、曲の設定に従う)。
    order.flatMap((field) => words[field] ?? (fields[field] === null ? [] : [argument(fields[field])])),
    optionWords(expected, gesture),
  );
}

/** `audio-set` のオプション。変える項目だけを書く (`--device default --sample-rate 96000 --buffer 256 --channels 3/4`)。 */
function audioWords({ device, sample_rate: rate, buffer, pair }: AudioChange): string[] {
  return [
    ...(device === undefined ? [] : ["--device", quote(device === "default" ? device : device.id)]),
    ...(rate === undefined ? [] : ["--sample-rate", rate === "default" ? rate : String(rate.hz)]),
    ...(buffer === undefined ? [] : ["--buffer", buffer === "default" ? buffer : String(buffer.frames)]),
    ...(pair === undefined ? [] : ["--channels", pair]),
  ];
}

/** 表示・新規・開く・保存・音声の設定も含めて、操作をそのまま再現する CLI の行を返す。 */
export function requestToCli(request: Request): string {
  switch (request.op) {
    case "dispatch":
      return toCli(request.command, request, request.gesture);
    case "batch":
      // まとめて実行するコマンドは、依頼と同じ形の JSON で渡す (`aoto batch '[{"type":"tempo_set","bpm":120}]'`)。
      return liveLine(request.op, [JSON.stringify(request.commands)], optionWords(request, request.gesture));
    case "show":
      return liveLine(request.op, []);
    case "audio_status":
    case "audio_devices":
    case "audio_restart":
    case "meters":
    case "midi_status":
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
      return liveLine(request.op, [], optionWords(request));
    case "open":
      return liveLine(request.op, [request.path], optionWords(request));
    case "save":
      return liveLine(
        request.op,
        request.path === null ? [] : [request.path],
        optionWords(request),
        // 確かめたうえで置き換える版の指紋 (CLI では `sha256:<16 進 64 桁>:<バイト数>`)。
        request.overwrite === undefined
          ? []
          : ["--overwrite", `sha256:${request.overwrite.sha256}:${request.overwrite.bytes}`],
      );
    case "recover":
      return liveLine(request.op, [request.journal], optionWords(request), request.force === true ? ["--force"] : []);
    case "asset_import":
      return liveLine("asset-import", [request.path], optionWords(request));
    case "asset_locate":
      return liveLine(
        "asset-locate",
        [argument(request.asset), request.path],
        optionWords(request),
        request.replace === true ? ["--replace"] : [],
      );
    case "job_status":
      return liveLine("job-status", [request.job]);
    case "job_cancel":
      return liveLine("job-cancel", request.job === undefined ? [] : [request.job]);
    case "sample_outline":
      return liveLine("sample-outline", [argument(request.asset)]);
    case "asset_verify":
    case "asset_unused":
      return liveLine(request.op.replaceAll("_", "-"), []);
    case "asset_purge":
      return liveLine("asset-purge", [], optionWords(request));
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
