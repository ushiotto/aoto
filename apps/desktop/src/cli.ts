import type { Command } from "./types";

/** GUI の操作と同じ意味の CLI コマンド文字列を返す (画面下部に表示する)。 */
export function toCli(command: Command): string {
  const { type, ...args } = command;
  const words = Object.values(args).map((v) => {
    const s = String(v);
    return /^[\w.+-]+$/.test(s) ? s : `'${s.replaceAll("'", "'\\''")}'`;
  });
  return ["aoto", type.replaceAll("_", "-"), ...words].join(" ");
}
