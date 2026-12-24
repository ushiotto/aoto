// 画面 (GUI) にまだ操作がなく、CLI からしか実行できない Command の一覧。
// ここに無い variant は必ず画面のどこかから dispatch されていなければならない (src/test/parity.test.ts が検査する)。
// 画面に操作を足したら、その行をここから消す。
import type { Command } from "./types";

export const cliOnly: Partial<Record<Command["type"], string>> = {
  track_remove: "トラックを消すボタンが画面にまだ無い (CLI: aoto track-remove <track>)",
  track_rename: "トラック名を書き換える欄が画面にまだ無い (CLI: aoto track-rename <track> <name>)",
};
