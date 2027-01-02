// 切れ目の線の帯のキー (src/logic/keymap.ts の表の一部)。線は、切るまで画面だけのもの。帯はフォーカスを 1 つだけ持ち、どれを選んでいるかは、
// その帯が言う。Enter (選んだ切れ目から次までを聞く) は、表の「確定する」。
import { cmd, DELETE, type Operation, type Produces } from "./keyPress";
import { pointer, request, screenOnly } from "./keyRow";
import { turns } from "./keyTurns";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const HELD = "切り分けるまで、切れ目は画面だけのもの (CLI は、場所を aoto clip-slice の --at で直に言う)";
const SLICE_CLI = "aoto --live clip-slice <TRACK> <SCENE> [--grid=<BEATS> | --at=<FRAME>...] [--dry-run]";
const HEAR_CLI = "aoto --live clip-hear <TRACK> <SCENE> --start=<FRAME> --end=<FRAME> [--over]";

/** 選んだ線を動かす。 */
const move = (op: LocalOp): Produces => ({ kind: "ui", reason: HELD, build: local(op) });

export const SLICE_KEYS = [
  ...turns("slice_step", { areas: ["slice"] }, [
    { way: "left", label: "選んだ切れ目を、10 ms 前へ動かす", produces: move("move_back") },
    { way: "right", label: "選んだ切れ目を、10 ms うしろへ動かす", produces: move("move_next") },
  ]),
  ...turns("slice_step_fine", { areas: ["slice"], held: { shift: true } }, [
    { way: "left", label: "選んだ切れ目を、細かく (1 ms) 前へ動かす", produces: move("fine_back") },
    { way: "right", label: "選んだ切れ目を、細かく (1 ms) うしろへ動かす", produces: move("fine_next") },
  ]),
  ...turns("slice_hop", { areas: ["slice"], held: { alt: true } }, [
    { way: "left", label: "選んだ切れ目を、前の打音の頭へ動かす", produces: move("hop_back") },
    { way: "right", label: "選んだ切れ目を、次の打音の頭へ動かす", produces: move("hop_next") },
  ]),
  {
    id: "slice_next",
    label: "次の切れ目を選ぶ",
    chords: [cmd("ArrowRight")],
    areas: ["slice"],
    repeat: true,
    produces: { kind: "ui", reason: HELD, build: local("next") },
  },
  {
    id: "slice_previous",
    label: "前の切れ目を選ぶ",
    chords: [cmd("ArrowLeft")],
    areas: ["slice"],
    repeat: true,
    produces: { kind: "ui", reason: HELD, build: local("previous") },
  },
  {
    id: "slice_remove",
    label: "選んだ切れ目を消す",
    chords: DELETE,
    areas: ["slice"],
    repeat: false,
    produces: { kind: "ui", reason: HELD, build: local("remove") },
  },
] as const satisfies readonly Operation[];

/** キーの無いもの。 */
export const SLICES = [
  request("slice_open", "オーディオクリップを切り分ける段を開く・閉じる", ["clip_slice"], SLICE_CLI),
  request("slice_rule", "打音の頭か、拍ごとに、切れ目を引く (まだ切らない)", ["clip_slice"], SLICE_CLI),
  request("slice_cut", "切れ目のとおりに、ドラムのパッドへ切り分ける", ["clip_slice"], SLICE_CLI),
  request("slice_play", "選んだ切れ目から次までを聞く (帯の上では Enter)", ["clip_hear"], HEAR_CLI),
  screenOnly("slice_add", "切れ目を足す", HELD),
  screenOnly("slice_delete", "選んだ切れ目を、ボタンで消す", HELD),
  screenOnly("slice_news_close", "切り分けの結果の知らせを片づける", "読み終えた知らせを、画面から消すだけ"),
  pointer(
    "slice_mute",
    "切り分けたあとで、2 重に聞こえるもとのトラックをミュートする",
    ["track_set_mute"],
    "切り分けた知らせの「もとをミュート」へ Tab で移り、Enter か Space",
  ),
] as const satisfies readonly Operation[];
