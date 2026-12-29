// ファイル操作の、CLI の書き方。
import type { FileAction } from "./fileRequests";

/**
 * ファイル操作と同じことをする CLI の書き方 (引数の形つき)。ショートカットの一覧 (src/logic/keymap.ts) に出す。
 * 実際に送った依頼の行は、`requestToCli` (src/logic/cli.ts) が作る。
 */
export const FILE_CLI: Readonly<Record<FileAction, string>> = {
  new: "aoto --live new",
  open: "aoto --live open <PATH>",
  save: "aoto --live save",
  save_as: "aoto --live save <PATH>",
  close: "aoto --live quit [--discard]",
};
