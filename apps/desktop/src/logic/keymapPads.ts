// ドラムのパッドの 4×4 のキー (src/logic/keymap.ts の表の一部)。マス目はフォーカスを 1 つだけ持ち、どのマスを選んでいるかは、その部品が言う。
// Enter (選んだパッドを鳴らす) は、表の「確定する」。選ぶだけでは、何も鳴らない。
import { DELETE, key, type Operation } from "./keyPress";
import { pointer, request, screenOnly, TAB_THEN_ENTER } from "./keyRow";
import { local } from "./localOps";

const PICK = "選んでいるパッドは、画面だけの状態 (CLI は、パッドを番号か ID で直に指す)";
const ON_PAD = `ドラムのトラックのデバイスチェーンで音源を開き、マス目で選んで、${TAB_THEN_ENTER}`;

const move = <Id extends string>(
  id: Id,
  label: string,
  name: string,
  op: "pick_back" | "pick_next" | "pick_up" | "pick_down" | "next_page" | "previous_page",
) => ({
  id,
  label,
  chords: [key(name)],
  areas: ["pads"] as const,
  repeat: true,
  produces: { kind: "ui" as const, reason: PICK, build: local(op) },
});

export const PAD_KEYS = [
  move("pad_right", "右のパッドを選ぶ", "ArrowRight", "pick_next"),
  move("pad_left", "左のパッドを選ぶ", "ArrowLeft", "pick_back"),
  move("pad_up", "上のパッドを選ぶ", "ArrowUp", "pick_up"),
  move("pad_down", "下のパッドを選ぶ", "ArrowDown", "pick_down"),
  move("pads_higher", "高いほうの 16 個を見せる", "PageUp", "next_page"),
  move("pads_lower", "低いほうの 16 個を見せる", "PageDown", "previous_page"),
  {
    id: "pad_remove",
    label: "選んだパッドを消す",
    chords: DELETE,
    areas: ["pads"],
    repeat: false,
    produces: { kind: "pointer", commands: ["pad_remove"], how: ON_PAD, build: local("remove") },
  },
] as const satisfies readonly Operation[];

/** キーの無いもの。 */
export const PADS = [
  screenOnly("pad_choose", "パッドを選ぶ (鳴らさない)", PICK),
  request(
    "pad_play",
    "選んだパッドを、トラックを通して 1 度鳴らす (マス目の上では Enter)",
    ["pad_play"],
    "aoto --live pad-play <TRACK> <PAD>",
  ),
  pointer("pad_add", "選んだ空のマスに、パッドを足す", ["pad_add"], ON_PAD),
  pointer("pad_edit", "パッドの名前・鳴らすノート・強さの範囲を変える", ["pad_rename", "pad_set_keys"], ON_PAD),
  pointer(
    "pad_exit",
    "パッドの出口 (音源のすぐうしろのラックの、どのチェーンに出るか) を選ぶ",
    ["pad_set_chain"],
    ON_PAD,
  ),
  pointer("pad_sample", "パッドの音を選ぶ・外す", ["pad_set_sample"], ON_PAD),
  pointer("pads_clear", "パッドをすべて消す", ["pads_clear"], ON_PAD),
] as const satisfies readonly Operation[];
