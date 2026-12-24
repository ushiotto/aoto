import type { Command, Expected, Request } from "../types";

type Fields<T extends Command["type"]> = Exclude<keyof Extract<Command, { type: T }>, "type">;

/**
 * 各 Command の引数を、CLI に渡す順に並べたもの (crates/aoto-core/src/command.rs の項目の順)。
 * 実際の CLI がこの順で読めることは、crates/aoto-cli のテスト every_line_the_gui_shows_reproduces_its_request が確かめる。
 */
const POSITIONALS: { readonly [T in Command["type"]]: readonly Fields<T>[] } = {
  track_add: ["name"],
  track_remove: ["track"],
  track_rename: ["track", "name"],
  track_set_gain: ["track", "db"],
  track_set_drive: ["track", "db"],
  track_set_instrument: ["track", "instrument"],
  track_set_distortion: ["track", "distortion"],
  track_set_crush_bits: ["track", "bits"],
  track_set_crush_rate: ["track", "hz"],
  track_set_filter: ["track", "filter"],
  track_set_cutoff: ["track", "hz"],
  track_set_resonance: ["track", "amount"],
  track_stop: ["track"],
  scene_add: ["name"],
  scene_launch: ["scene"],
  clip_set: ["track", "scene", "name"],
  clip_clear: ["track", "scene"],
  clip_set_length: ["track", "scene", "beats"],
  note_add: ["track", "scene", "pitch", "start", "length", "velocity"],
  note_remove: ["track", "scene", "note"],
  note_move: ["track", "scene", "note", "pitch", "start"],
  note_set_length: ["track", "scene", "note", "length"],
  note_set_velocity: ["track", "scene", "note", "velocity"],
  notes_clear: ["track", "scene"],
  clip_launch: ["track", "scene"],
  tempo_set: ["bpm"],
  undo: [],
  redo: [],
};

/** シェルが 1 語として読む形にする。 */
const quote = (word: string) => (/^[\w.+\-/:]+$/u.test(word) ? word : `'${word.replaceAll("'", "'\\''")}'`);

/**
 * 起動中のアプリに対して実行する CLI の行。`-` で始まる引数がオプションと読まれないよう、その前に `--` を置く。
 * `options` (`--expected-revision 12` など) はサブコマンドの前に置く (CLI の使い方に出る順: 文書、revision、合言葉)。
 */
function liveLine(subcommand: string, words: readonly string[], options: readonly string[] = []): string {
  const separator = words.some((word) => word.startsWith("-")) ? ["--"] : [];
  return ["aoto", "--live", ...options, subcommand, ...separator, ...words.map((word) => quote(word))].join(" ");
}

/** 引数 1 つを CLI の書き方にする。対象を ID で指す `{ id }` / `{ clip }` は `id:17` / `clip:17`、ほかはそのまま。 */
function argument(value: unknown): string {
  if (typeof value === "object" && value !== null) {
    if ("id" in value) return `id:${String(value.id)}`;
    if ("clip" in value) return `clip:${String(value.clip)}`;
  }
  return String(value);
}

/**
 * サブコマンドの前に置くオプション (`--expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 --gesture tempo:12`)。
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
  const order: readonly string[] = POSITIONALS[command.type];
  return liveLine(
    command.type.replaceAll("_", "-"),
    order.map((field) => argument(fields[field])),
    optionWords(expected, gesture),
  );
}

/** 表示・新規・開く・保存も含めて、操作をそのまま再現する CLI の行を返す。 */
export function requestToCli(request: Request): string {
  switch (request.op) {
    case "dispatch":
      return toCli(request.command, request, request.gesture);
    case "batch":
      // まとめて実行するコマンドは、依頼と同じ形の JSON で渡す (`aoto batch '[{"type":"tempo_set","bpm":120}]'`)。
      return liveLine(request.op, [JSON.stringify(request.commands)], optionWords(request, request.gesture));
    case "show":
      return liveLine(request.op, []);
    case "new":
      return liveLine(request.op, [], optionWords(request));
    case "open":
      return liveLine(request.op, [request.path], optionWords(request));
    case "save":
      return liveLine(request.op, request.path === null ? [] : [request.path], optionWords(request));
    default:
      return request satisfies never;
  }
}

/** パスの最後の部分 (ファイル名)。 */
export function fileName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}
