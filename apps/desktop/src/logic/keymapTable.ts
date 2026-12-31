// 音から表を切る欄のキーとボタン (src/logic/keymap.ts の表の一部)。選ぶだけなら、画面だけのもの。切るのは、依頼 1 つ。
import { key, request, screenOnly, shift, type Operation } from "./keyPress";
import { local } from "./localOps";

const HELD = "切るまで、範囲は画面だけのもの (CLI は aoto table-cut の --start と --end で直に言う)";
const CUT_CLI = "aoto --live table-cut <TRACK> (--asset=<ASSET> | --file=<PATH>) [--dry-run]";

export const TABLE_KEYS = [
  {
    id: "table_range_step",
    label: "音から切る範囲の端を動かす (←→ 音の長さの 1/100)",
    chords: [key("ArrowLeft"), key("ArrowRight")],
    areas: ["table"],
    repeat: true,
    produces: {
      kind: "ui",
      reason: HELD,
      build: (context) => local(context.key === "ArrowRight" ? "move_next" : "move_back")(context),
    },
  },
  {
    id: "table_range_fine",
    label: "音から切る範囲の端を細かく動かす (←→ 1/1000)",
    chords: [shift("ArrowLeft"), shift("ArrowRight")],
    areas: ["table"],
    repeat: true,
    produces: {
      kind: "ui",
      reason: HELD,
      build: (context) => local(context.key === "ArrowRight" ? "fine_next" : "fine_back")(context),
    },
  },
] as const satisfies readonly Operation[];

/** キーの無いもの。 */
export const TABLES = [
  screenOnly("table_cut_open", "音から表を切る欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  request("table_cut_choose", "切る音を、プロジェクトの音声ファイルから選ぶ (まだ切らない)", ["table_cut"], CUT_CLI),
  request("table_cut_file", "切る音を、WAV のファイルから選ぶ (まだ切らない)", ["table_cut"], CUT_CLI),
  request("table_cut", "選んだとおりに音から表を切り、このトラックで鳴らす", ["table_cut"], CUT_CLI),
] as const satisfies readonly Operation[];
