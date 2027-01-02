// エンベロープの欄のキー (src/logic/keymap.ts の表の一部)。欄はフォーカスを 1 つだけ持ち、どの点を選んでいるかは、その欄が言う。
import type { Action } from "./action";
import { bendPoints } from "./laneBendCommands";
import { deletePoints, raisePoints, stepPoints } from "./laneCommands";
import { cmd, DELETE, shiftCmd, type Context, type Operation, type Produces } from "./keyPress";
import { turns, type Arrow } from "./keyTurns";
import type { PickedPoints } from "./lanePicked";
import { local } from "./localOps";
import type { Direction } from "./trackCommands";

const step = (way: Arrow, fine: boolean): Produces => {
  const moved = (picked: PickedPoints): Action => {
    switch (way) {
      case "left":
        return stepPoints(picked, -1, fine);
      case "right":
        return stepPoints(picked, 1, fine);
      case "up":
        return raisePoints(picked, 1, fine);
      case "down":
        return raisePoints(picked, -1, fine);
      default:
        return way satisfies never;
    }
  };
  return {
    kind: "actions",
    commands: ["envelope_move_point", "envelope_set"],
    build: ({ focus: { picked } }) => (picked ? [moved(picked)] : []),
  };
};

const bend = (direction: Direction, fine: boolean): Produces => ({
  kind: "actions",
  commands: ["envelope_set_point", "envelope_set"],
  build: ({ focus: { picked } }) => (picked ? [bendPoints(picked, direction, fine)] : []),
});

const removePicked = ({ focus: { picked } }: Context): readonly Action[] => (picked ? [deletePoints(picked)] : []);

const PICK = "選んでいる点は、画面だけの状態 (CLI は、点を番号で直に指す)";

export const LANE_KEYS = [
  ...turns("envelope_step", { areas: ["lane", "line"] }, [
    { way: "left", label: "選んだ点を、16 分音符だけ前へ動かす", produces: step("left", false) },
    { way: "right", label: "選んだ点を、16 分音符だけうしろへ動かす", produces: step("right", false) },
    { way: "up", label: "選んだ点を、つまみの 1 刻みだけ上げる", produces: step("up", false) },
    { way: "down", label: "選んだ点を、つまみの 1 刻みだけ下げる", produces: step("down", false) },
  ]),
  ...turns("envelope_step_fine", { areas: ["lane", "line"], held: { shift: true } }, [
    { way: "left", label: "選んだ点を、細かく (1/100 拍) 前へ動かす", produces: step("left", true) },
    { way: "right", label: "選んだ点を、細かく (1/100 拍) うしろへ動かす", produces: step("right", true) },
    { way: "up", label: "選んだ点を、細かく上げる", produces: step("up", true) },
    { way: "down", label: "選んだ点を、細かく下げる", produces: step("down", true) },
  ]),
  ...turns("envelope_bend", { areas: ["lane", "line"], held: { alt: true } }, [
    { way: "up", label: "選んだ点から次の点までの線を、上へ 5 % 曲げる", produces: bend(1, false) },
    { way: "down", label: "選んだ点から次の点までの線を、下へ 5 % 曲げる", produces: bend(-1, false) },
  ]),
  ...turns("envelope_bend_fine", { areas: ["lane", "line"], held: { alt: true, shift: true } }, [
    { way: "up", label: "選んだ点から次の点までの線を、細かく (1 %) 上へ曲げる", produces: bend(1, true) },
    { way: "down", label: "選んだ点から次の点までの線を、細かく (1 %) 下へ曲げる", produces: bend(-1, true) },
  ]),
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
