// 切れ目の線の帯のキー (src/logic/keymap.ts の表の一部)。線は、切るまで画面だけのもの。帯はフォーカスを 1 つだけ持ち、どれを選んでいるかは、
// その帯が言う。Enter (選んだ切れ目から次までを聞く) は、表の「確定する」。
import { cmd, DELETE, key, option, pointer, request, screenOnly, shift, type Chord, type Operation } from "./keyPress";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const HELD = "切り分けるまで、切れ目は画面だけのもの (CLI は、場所を aoto clip-slice の --at で直に言う)";
const SLICE_CLI = "aoto --live clip-slice <TRACK> <SCENE> [--grid=<BEATS> | --at=<FRAME>...] [--dry-run]";
const HEAR_CLI = "aoto --live clip-hear <TRACK> <SCENE> --start=<FRAME> --end=<FRAME> [--over]";

/** 左右の矢印で、選んだ線を動かす。 */
const move = <Id extends string>(
  id: Id,
  label: string,
  chord: (arrow: string) => Chord,
  [back, next]: readonly [LocalOp, LocalOp],
) => ({
  id,
  label,
  chords: [chord("ArrowLeft"), chord("ArrowRight")],
  areas: ["slice"] as const,
  repeat: true,
  produces: {
    kind: "ui" as const,
    reason: HELD,
    build: (context: Parameters<ReturnType<typeof local>>[0] & { key: string }) =>
      local(context.key === "ArrowRight" ? next : back)(context),
  },
});

export const SLICE_KEYS = [
  move("slice_step", "選んだ切れ目を動かす (←→ 10 ms)", key, ["move_back", "move_next"]),
  move("slice_step_fine", "選んだ切れ目を細かく動かす (←→ 1 ms)", shift, ["fine_back", "fine_next"]),
  move("slice_hop", "選んだ切れ目を、前・次の打音の頭へ動かす", option, ["hop_back", "hop_next"]),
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
