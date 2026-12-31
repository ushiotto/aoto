// LFO の欄のキー (src/logic/keymap.ts の表の一部)。効くのは、量と始まりのつまみの上: どれのことかは、そのつまみが言う。
import type { Action } from "./action";
import { directionOf } from "./chainKeys";
import {
  ARROWS,
  DELETE,
  FINE_ARROWS,
  pointer,
  screenOnly,
  TAB_THEN_ENTER,
  type Context,
  type Operation,
} from "./keyPress";
import { clearTarget, stepPart } from "./lfo";

const STEPS = ["lfo_set_depth", "lfo_set_phase"] as const;
const step =
  (fine: boolean) =>
  ({ focus: { lfo }, key }: Context): readonly Action[] =>
    lfo ? [stepPart(lfo, directionOf(key), fine)] : [];

export const LFO_KEYS = [
  {
    id: "lfo_step",
    label: "LFO の量か始まりを 5 % 動かす",
    chords: ARROWS,
    areas: ["lfo"],
    repeat: true,
    produces: { kind: "actions", commands: STEPS, build: step(false) },
  },
  {
    id: "lfo_step_fine",
    label: "LFO の量か始まりを 1 % 動かす",
    chords: FINE_ARROWS,
    areas: ["lfo"],
    repeat: true,
    produces: { kind: "actions", commands: STEPS, build: step(true) },
  },
  {
    id: "lfo_target_delete",
    label: "フォーカスのある LFO の先を外す",
    chords: DELETE,
    areas: ["lfo"],
    repeat: false,
    produces: {
      kind: "actions",
      commands: ["lfo_clear_target"],
      build: ({ focus: { lfo } }) => (lfo?.part === "depth" ? [clearTarget(lfo, lfo.target)] : []),
    },
  },
] as const satisfies readonly Operation[];

/** LFO の段への行き方。 */
const IN_LFO = `トラックかマスターのデバイスの面の、いちばん下の LFO の段で、${TAB_THEN_ENTER}`;
export const LFOS = [
  pointer("lfo_add", "LFO を足す (1 小節のサイン)", ["lfo_add"], IN_LFO),
  pointer("lfo_remove", "LFO を消す", ["lfo_remove"], IN_LFO),
  pointer("lfo_shape", "LFO の形を選ぶ", ["lfo_set_shape"], "LFO の段の選択欄へ Tab で移り、矢印で選ぶ"),
  pointer("lfo_rate", "LFO の速さを選ぶか、打ち込む", ["lfo_set_rate"], "LFO の段の選択欄へ Tab で移り、矢印で選ぶ"),
  pointer(
    "lfo_seed",
    "サンプル & ホールドの種を打ち込む",
    ["lfo_set_seed"],
    "LFO の段の「種」の欄へ Tab で移り、書いて Enter",
  ),
  pointer(
    "lfo_dial",
    "LFO の量か始まりを、つまみで動かすか打ち込む",
    ["lfo_set_depth", "lfo_set_phase"],
    "つまみへ Tab で移り、矢印か、Enter で打ち込む",
  ),
  pointer(
    "lfo_map",
    "LFO の先を、つまみを押して選ぶ",
    ["lfo_set_depth"],
    "LFO の段の「＋ 先を選ぶ」の一覧へ Tab で移り、矢印で選ぶ",
  ),
  pointer("lfo_unmap", "LFO の先を外す", ["lfo_clear_target"], IN_LFO),
  screenOnly("lfo_map_end", "LFO の先を、つまみで選ぶのを終える", "選んでいるあいだだけの操作で、曲は何も変わらない"),
  screenOnly("lfo_fold", "LFO の段をたたむ・開く", "見え方だけで、曲は何も変わらない"),
] as const satisfies readonly Operation[];
