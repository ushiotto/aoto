// ノートを足す操作 (⌘D、⌘V、Option を押したドラッグ) と、足されたものを選ぶこと。DOM に依存しない。
import type { ClipId } from "../types";
import type { Alone } from "./action";
import type { Focus } from "./keyPress";
import { awaiting, settledChoice } from "./noteChoice";
import { createComing } from "./noteCopies";

/** いまの選択と、それを替える口。 */
export type Chooser = Partial<Pick<Focus, "notes" | "choose">>;

/** ノートを足す操作。足されたものを、答えが届いたら選ぶ。続けて押したものは、待たずに、足されるものに効く。 */
export function addingNotes(
  { notes = null, choose }: Chooser,
  clip: ClipId,
  alone: Alone["alone"],
  made = createComing(clip),
): Alone {
  const settle = () => {
    // 待つあいだに選び直していたら、そのまま。
    choose?.(settledChoice, "stay");
  };
  return {
    alone,
    asked: () => {
      choose?.(() => awaiting(notes, clip, made), "roll");
    },
    sent: made.sent,
    passed: (view) => {
      made.passed(view);
      settle();
    },
    refused: () => {
      made.refused();
      settle();
    },
  };
}
