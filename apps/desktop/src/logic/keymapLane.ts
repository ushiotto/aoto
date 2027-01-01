// エンベロープの欄のキー (src/logic/keymap.ts の表の一部)。欄はフォーカスを 1 つだけ持ち、どの点を選んでいるかは、その欄が言う。
import type { Action } from "./action";
import { bendPoints } from "./laneBendCommands";
import { deletePoints, raisePoints, stepPoints } from "./laneCommands";
import { ARROWS, cmd, DELETE, FINE_ARROWS, option, shiftCmd, type Context, type Operation } from "./keyPress";
import { local } from "./localOps";

const nudgePoints =
  (fine: boolean) =>
  ({ key, focus: { picked } }: Context): readonly Action[] => {
    if (!picked) return [];
    const steps = {
      ArrowLeft: stepPoints(picked, -1, fine),
      ArrowRight: stepPoints(picked, 1, fine),
      ArrowUp: raisePoints(picked, 1, fine),
      ArrowDown: raisePoints(picked, -1, fine),
    };
    return Object.entries(steps).flatMap(([name, step]) => (name === key ? [step] : []));
  };

const bendPicked =
  (fine: boolean) =>
  ({ key, focus: { picked } }: Context): readonly Action[] =>
    picked ? [bendPoints(picked, key === "ArrowUp" ? 1 : -1, fine)] : [];

const BENDS = [option("ArrowUp"), option("ArrowDown")];
const FINE_BENDS = [
  { key: "ArrowUp", alt: true, shift: true },
  { key: "ArrowDown", alt: true, shift: true },
] as const;

const removePicked = ({ focus: { picked } }: Context): readonly Action[] => (picked ? [deletePoints(picked)] : []);

const PICK = "選んでいる点は、画面だけの状態 (CLI は、点を番号で直に指す)";

export const LANE_KEYS = [
  {
    id: "envelope_step",
    label: "選んだ点を動かす (←→ 16 分音符、↑↓ つまみの 1 刻み)",
    chords: ARROWS,
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "actions", commands: ["envelope_move_point", "envelope_set"], build: nudgePoints(false) },
  },
  {
    id: "envelope_step_fine",
    label: "選んだ点を細かく動かす (←→ 1/100 拍)",
    chords: FINE_ARROWS,
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "actions", commands: ["envelope_move_point", "envelope_set"], build: nudgePoints(true) },
  },
  {
    id: "envelope_bend",
    label: "選んだ点から次の点までの線を、上・下へ 5 % 曲げる",
    chords: BENDS,
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "actions", commands: ["envelope_set_point", "envelope_set"], build: bendPicked(false) },
  },
  {
    id: "envelope_bend_fine",
    label: "選んだ点から次の点までの線を、細かく曲げる (1 %)",
    chords: FINE_BENDS,
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "actions", commands: ["envelope_set_point", "envelope_set"], build: bendPicked(true) },
  },
  {
    id: "envelope_remove",
    label: "選んだ点を消す",
    chords: DELETE,
    areas: ["lane", "line"],
    repeat: false,
    produces: {
      kind: "actions",
      commands: ["envelope_remove_point", "envelope_set", "envelope_clear"],
      build: removePicked,
    },
  },
  {
    id: "envelope_next",
    label: "次の点を選ぶ",
    chords: [cmd("ArrowRight")],
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("next") },
  },
  {
    id: "envelope_previous",
    label: "前の点を選ぶ",
    chords: [cmd("ArrowLeft")],
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("previous") },
  },
  {
    id: "envelope_extend",
    label: "次の点までを選ぶ",
    chords: [shiftCmd("ArrowRight")],
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("extend_next") },
  },
  {
    id: "envelope_extend_back",
    label: "前の点までを選ぶ",
    chords: [shiftCmd("ArrowLeft")],
    areas: ["lane", "line"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("extend_previous") },
  },
  {
    id: "envelope_all",
    label: "点をすべて選ぶ",
    chords: [cmd("a")],
    areas: ["lane", "line"],
    repeat: false,
    produces: { kind: "ui", reason: PICK, build: local("select_all") },
  },
] as const satisfies readonly Operation[];
