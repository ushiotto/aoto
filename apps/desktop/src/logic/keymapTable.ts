// 音から表を切る欄のキーとボタン (src/logic/keymap.ts の表の一部)。選ぶだけなら、画面だけのもの。切るのは、依頼 1 つ。
import type { Operation, Produces } from "./keyPress";
import { request, screenOnly } from "./keyRow";
import { turns } from "./keyTurns";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const HELD = "切るまで、範囲は画面だけのもの (CLI は aoto table-cut の --start と --end で直に言う)";
const CUT_CLI = "aoto --live table-cut <TRACK> (--asset=<ASSET> | --file=<PATH>) [--dry-run]";

const move = (op: LocalOp): Produces => ({ kind: "ui", reason: HELD, build: local(op) });

export const TABLE_KEYS = [
  ...turns("table_range_step", { areas: ["table"] }, [
    { way: "left", label: "音から切る範囲の端を、音の長さの 1/100 だけ前へ動かす", produces: move("move_back") },
    { way: "right", label: "音から切る範囲の端を、音の長さの 1/100 だけうしろへ動かす", produces: move("move_next") },
  ]),
  ...turns("table_range_fine", { areas: ["table"], held: { shift: true } }, [
    { way: "left", label: "音から切る範囲の端を、細かく (1/1000) 前へ動かす", produces: move("fine_back") },
    { way: "right", label: "音から切る範囲の端を、細かく (1/1000) うしろへ動かす", produces: move("fine_next") },
  ]),
] as const satisfies readonly Operation[];

/** キーの無いもの。 */
export const TABLES = [
  screenOnly("table_cut_open", "音から表を切る欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  request("table_cut_choose", "切る音を、プロジェクトの音声ファイルから選ぶ (まだ切らない)", ["table_cut"], CUT_CLI),
  request("table_cut_file", "切る音を、WAV のファイルから選ぶ (まだ切らない)", ["table_cut"], CUT_CLI),
  request("table_cut", "選んだとおりに音から表を切り、このトラックで鳴らす", ["table_cut"], CUT_CLI),
] as const satisfies readonly Operation[];
