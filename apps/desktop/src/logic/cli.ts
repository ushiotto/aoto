import type { ExternalRequest } from "../api";
import type { Command } from "../types";

const quote = (v: unknown) => {
  const s = String(v);
  return /^[\w.+\-/]+$/u.test(s) ? s : `'${s.replaceAll("'", "'\\''")}'`;
};

/** GUI の操作と同じ意味の CLI コマンド文字列を返す (画面下部に表示する)。 */
export function toCli(command: Command): string {
  const { type, ...args } = command;
  return ["aoto", type.replaceAll("_", "-"), ...Object.values(args).map((value) => quote(value))].join(" ");
}

/** 新規・開く・保存も含めて、操作と同じ意味の CLI コマンド文字列を返す。 */
export function requestToCli(request: ExternalRequest): string {
  if (request.op === "dispatch") return toCli(request.command);
  const path = request.op === "new" ? null : request.path;
  return ["aoto", "--live", request.op, ...(path === null ? [] : [quote(path)])].join(" ");
}

/** パスの最後の部分 (ファイル名)。 */
export function fileName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}
