import { useCallback, useMemo, useState } from "react";
import type { Action } from "../logic/action";
import { createEditor, type Editor } from "../logic/editor";
import { EMPTY_HAND, withHand, type Hand, type TurnEvent } from "../logic/hand";
import type { After } from "../logic/closeWait";
import { createOutbox, type Courier, type Delivery, type Outbox } from "../logic/outbox";
import type { View } from "../types";
import { useAfter } from "./useAfter";
import type { Grasp } from "./useTurn";

export interface Edits {
  /** プロジェクトを変える経路。CLI の `aoto --live <コマンド>` と同じ操作。 */
  run: (action: Action) => void;
  /** つまみのドラッグ。 */
  grasp: Grasp;
  /** 画面に出す表示: アプリの表示に、掴んでいる値と、まだ答えの届いていない値を重ねたもの。 */
  shown: View | null;
}

interface Wiring {
  /** アプリの表示。依頼の前提は、これで決める。 */
  view: View | null;
  hand: Hand;
  editor: Editor;
  show: (delivery: Delivery) => void;
}

interface Desk {
  /** 画面が消えたら、待っているものをすべてやめる時計。 */
  after: After;
  outbox: Outbox;
  editor: Editor;
  hand: Hand;
}

/** 依頼の列と、操作の入口を 1 つずつ作り、つまみの値の状態を、画面に出すために写しておく。`waiting` は、答えを待っている依頼を伝える口。 */
export function useEditor(execute: Courier["execute"], waiting: Courier["waiting"]): Desk {
  const after = useAfter();
  const [outbox] = useState(() => createOutbox({ execute, after, waiting }));
  const [hand, setHand] = useState(EMPTY_HAND);
  const [editor] = useState(() => createEditor({ outbox, now: Date.now, changed: setHand }));
  return { after, outbox, editor, hand };
}

/** 文書の中身を変える 2 つの口 (1 回ずつの操作と、つまみのドラッグ) を、src/logic/editor.ts につなぐ。 */
export function useEdits({ view, hand, editor, show }: Wiring): Edits {
  const run = useCallback(
    (action: Action) => {
      if (view !== null) editor.run(view, action, show);
    },
    [view, editor, show],
  );
  const turn = useCallback(
    (event: TurnEvent) => {
      if (view !== null) editor.turn(view, event, show);
    },
    [view, editor, show],
  );
  const shown = useMemo(() => view && { ...view, project: withHand(hand, view.project) }, [view, hand]);
  return { run, grasp: { drag: hand.drag, turn }, shown };
}
