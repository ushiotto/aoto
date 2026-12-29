import { useCallback, useMemo } from "react";
import type { Action } from "../logic/action";
import type { Editor } from "../logic/editor";
import { withHand, type Hand, type TurnEvent } from "../logic/hand";
import type { Delivery } from "../logic/outbox";
import type { View } from "../types";
import { useOpenParts } from "./useOpenParts";
import type { Grasp } from "./useTurn";

export interface Edits {
  /** プロジェクトを変える経路。CLI の `aoto --live <コマンド>` と同じ操作。 */
  run: (action: Action) => void;
  /** つまみのドラッグ。 */
  grasp: Grasp;
  /** 画面に出す表示: アプリの表示に、掴んでいる値と、まだ答えの届いていない値を重ねたもの。 */
  shown: View | null;
}

/** クリップの欄に出すものと、そこでの操作の口: 欄の操作の前提は、欄に出ているもので決める。 */
export interface Roll extends Pick<Edits, "run"> {
  view: View | null;
  /** 新しい中身を待っていて、出しているのは前の中身。 */
  busy: boolean;
}

interface Wiring {
  hand: Hand;
  editor: Editor;
  show: (delivery: Delivery) => void;
}

const useRun = (view: View | null, { editor, show }: Pick<Wiring, "editor" | "show">, kept = false) =>
  useCallback(
    (action: Action) => {
      if (view !== null) editor.run(view, action, show, kept);
    },
    [view, editor, show, kept],
  );

const useShown = (view: View | null, hand: Hand) =>
  useMemo(() => view && { ...view, project: withHand(hand, view.project) }, [view, hand]);

/** 文書の中身を変える 2 つの口 (1 回ずつの操作と、つまみのドラッグ) を、src/logic/editor.ts につなぐ。 */
export function useEdits(
  state: Parameters<typeof useOpenParts>[1],
  parts: Parameters<typeof useOpenParts>[0],
  { hand, editor, show }: Wiring,
): Edits & { roll: Roll } {
  // 依頼の前提は、アプリの表示で決める。
  const { view } = state;
  const drawn = useOpenParts(parts, state);
  const run = useRun(view, { editor, show });
  const busy = drawn !== null && drawn !== view;
  const seen = busy ? drawn : view;
  const runSeen = useRun(seen, { editor, show }, busy);
  const turn = useCallback(
    (event: TurnEvent) => {
      if (view !== null) editor.turn(view, event, show);
    },
    [view, editor, show],
  );
  const shown = useShown(view, hand);
  const shownThere = useShown(seen, hand);
  const roll = { view: busy ? shownThere : shown, run: runSeen, busy };
  return { run, grasp: { drag: hand.drag, turn }, shown, roll };
}
