import type { Command, Request } from "../types";

type Fields<T extends Command["type"]> = Exclude<keyof Extract<Command, { type: T }>, "type">;

/**
 * 各 Command の引数を、CLI に渡す順に並べたもの (crates/aoto-core/src/command.rs の項目の順)。
 * 実際の CLI がこの順で読めることは、crates/aoto-cli のテスト every_line_the_gui_shows_reproduces_its_request が確かめる。
 */
const POSITIONALS: { readonly [T in Command["type"]]: readonly Fields<T>[] } = {
  track_add: ["name"],
  track_remove: ["track"],
  track_rename: ["track", "name"],
  device_insert: ["track", "position", "kind"],
  device_remove: ["track", "device"],
  device_move: ["track", "device", "position"],
  device_set_bypass: ["track", "device", "bypassed"],
  device_set_param: ["track", "device", "param", "value"],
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
 * `options` (`--expected-revision 12` など) はサブコマンドの前に、`flags` (`--overwrite` など) はすぐ後ろに置く。
 */
function liveLine(
  subcommand: string,
  words: readonly string[],
  options: readonly string[] = [],
  flags: readonly string[] = [],
): string {
  const separator = words.some((word) => word.startsWith("-")) ? ["--"] : [];
  const line = ["aoto", "--live", ...options, subcommand, ...flags, ...separator, ...words.map((word) => quote(word))];
  return line.join(" ");
}

/** 引数 1 つを CLI の書き方にする。対象を ID で指す `{ id }` / `{ clip }` は `id:17` / `clip:17`、ほかはそのまま。 */
function argument(value: unknown): string {
  if (typeof value === "object" && value !== null) {
    if ("id" in value) return `id:${String(value.id)}`;
    if ("clip" in value) return `clip:${String(value.clip)}`;
  }
  return String(value);
}

/** サブコマンドの前に置くオプション (`--expected-revision 12 --gesture tempo:12`)。 */
function optionWords(expectedRevision?: number, gesture?: string): string[] {
  return [
    ...(expectedRevision === undefined ? [] : ["--expected-revision", String(expectedRevision)]),
    ...(gesture === undefined ? [] : ["--gesture", quote(gesture)]),
  ];
}

/**
 * GUI の操作を、起動中のアプリに対してそのまま再現する CLI の行を返す (画面下部に表示する)。
 * `gesture` は、つまみを続けて動かしたときの合言葉 (src/logic/gesture.ts)。
 */
export function toCli(command: Command, expectedRevision?: number, gesture?: string): string {
  const fields: Record<string, unknown> = command;
  const order: readonly string[] = POSITIONALS[command.type];
  return liveLine(
    command.type.replaceAll("_", "-"),
    order.map((field) => argument(fields[field])),
    optionWords(expectedRevision, gesture),
  );
}

/** 表示・新規・開く・保存も含めて、操作をそのまま再現する CLI の行を返す。 */
export function requestToCli(request: Request): string {
  switch (request.op) {
    case "dispatch":
      return toCli(request.command, request.expected_revision, request.gesture);
    case "batch":
      // まとめて実行するコマンドは、依頼と同じ形の JSON で渡す (`aoto batch '[{"type":"tempo_set","bpm":120}]'`)。
      return liveLine(
        request.op,
        [JSON.stringify(request.commands)],
        optionWords(request.expected_revision, request.gesture),
      );
    case "show":
    case "new":
      return liveLine(request.op, []);
    case "open":
      return liveLine(request.op, [request.path]);
    case "save":
      return liveLine(
        request.op,
        request.path === null ? [] : [request.path],
        [],
        request.overwrite === true ? ["--overwrite"] : [],
      );
    case "recover":
      return liveLine(request.op, [request.journal], [], request.force === true ? ["--force"] : []);
    case "recovery_discard":
      return liveLine("recovery-discard", [request.journal]);
    default:
      return request satisfies never;
  }
}

/** パスの最後の部分 (ファイル名)。 */
export function fileName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}
