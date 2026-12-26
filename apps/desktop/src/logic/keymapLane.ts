// エンベロープの欄のキー (src/logic/keymap.ts の表の一部)。欄はフォーカスを 1 つだけ持ち、どの点を選んでいるかは、その欄が言う。
import type { Action } from "./action";
import { deletePoints, raisePoints, stepPoints, type LaneSpot } from "./laneCommands";
import { ARROWS, cmd, DELETE, FINE_ARROWS, shiftCmd, type Context, type Operation } from "./keyPress";
import { local } from "./localOps";
import { openClip } from "./slots";

/** 選んでいる点。開いているクリップの、フォーカスのある欄のもの。 */
function spotOf({ state, focus }: Context): LaneSpot | null {
  const open = state.view && openClip(state.view.project, state.selected);
  if (!open || !focus.points) return null;
  const { lane, first, last, count } = focus.points;
  return { at: { track: open.track.id, clip: open.clip.id }, key: lane, first, last, count };
}

const nudgePoints =
  (fine: boolean) =>
  (context: Context): readonly Action[] => {
    const spot = spotOf(context);
    if (spot === null) return [];
    switch (context.key) {
      case "ArrowLeft":
        return [stepPoints(spot, -1, fine)];
      case "ArrowRight":
        return [stepPoints(spot, 1, fine)];
      case "ArrowUp":
        return [raisePoints(spot, 1, fine)];
      default:
        return [raisePoints(spot, -1, fine)];
    }
  };

function removePicked(context: Context): readonly Action[] {
  const spot = spotOf(context);
  return spot === null ? [] : [{ alone: deletePoints(spot) }];
}

const PICK = "選んでいる点は、画面だけの状態 (CLI は、点を番号で直に指す)";

export const LANE_KEYS = [
  {
    id: "envelope_step",
    label: "選んだ点を動かす (←→ 16 分音符、↑↓ つまみの 1 刻み)",
    chords: ARROWS,
    areas: ["lane"],
    repeat: true,
    produces: { kind: "actions", commands: ["envelope_move_point", "envelope_set"], build: nudgePoints(false) },
  },
  {
    id: "envelope_step_fine",
    label: "選んだ点を細かく動かす (←→ 1/100 拍)",
    chords: FINE_ARROWS,
    areas: ["lane"],
    repeat: true,
    produces: { kind: "actions", commands: ["envelope_move_point", "envelope_set"], build: nudgePoints(true) },
  },
  {
    id: "envelope_remove",
    label: "選んだ点を消す",
    chords: DELETE,
    areas: ["lane"],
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
    areas: ["lane"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("next") },
  },
  {
    id: "envelope_previous",
    label: "前の点を選ぶ",
    chords: [cmd("ArrowLeft")],
    areas: ["lane"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("previous") },
  },
  {
    id: "envelope_extend",
    label: "次の点までを選ぶ",
    chords: [shiftCmd("ArrowRight")],
    areas: ["lane"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("extend_next") },
  },
  {
    id: "envelope_extend_back",
    label: "前の点までを選ぶ",
    chords: [shiftCmd("ArrowLeft")],
    areas: ["lane"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("extend_previous") },
  },
  {
    id: "envelope_all",
    label: "点をすべて選ぶ",
    chords: [cmd("a")],
    areas: ["lane"],
    repeat: false,
    produces: { kind: "ui", reason: PICK, build: local("select_all") },
  },
] as const satisfies readonly Operation[];
