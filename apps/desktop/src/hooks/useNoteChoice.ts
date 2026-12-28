import type { NoteClip } from "../logic/clips";
import { asMarked, everyNote, liveChoice, onlyNote, toggledNote, type NoteChoice } from "../logic/noteChoice";
import type { NoteId } from "../types";
import type { Quantizing } from "../logic/quantize";
import type { Chooser } from "../logic/noteAdding";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";

export interface NoteHand {
  /** 選んでいるノート。なければ null。 */
  choice: NoteChoice | null;
  choose: (next: NoteChoice | null) => void;
  /** `note` だけを選ぶ。 */
  only: (note: NoteId) => void;
  /** `note` を足す・外す。 */
  toggle: (note: NoteId) => void;
  /** いま印の付いているものを掴んだ: 写したものが届いても、選び直さない。 */
  grasp: () => void;
  /** ノートを足す操作に渡す口: 足されたものを選ぶ。 */
  chooser: Chooser;
  /** ノートのキーを引き受ける属性。欄を囲む要素に付ける。 */
  target: ReturnType<typeof useKeyTarget>;
}

/** ピアノロールで選んでいるノート。画面だけの状態。消えたものは外れ、戻っても選ばれない。Escape で、すべて外す。 */
export function useNoteChoice(clip: NoteClip, quantizing: Quantizing): NoteHand {
  const [choice, choose] = useBound<NoteChoice>((held) => liveChoice(held, clip));
  const chooser: Chooser = {
    notes: choice,
    choose: (next, focus) => {
      choose(next);
      if (focus === "roll") document.querySelector<HTMLElement>("section.roll")?.focus({ preventScroll: true });
    },
  };
  const target = useKeyTarget({
    notes: () => choice,
    choose: chooser.choose,
    quantizing: () => quantizing,
    select_all: () => {
      choose(everyNote(clip));
    },
    ...(choice === null
      ? {}
      : {
          cancel: () => {
            choose(null);
          },
        }),
  });
  return {
    choice,
    choose,
    only: (note) => {
      choose((held) => onlyNote(held, clip.id, note));
    },
    toggle: (note) => {
      choose((held) => toggledNote(held, clip.id, note));
    },
    grasp: () => {
      choose(asMarked);
    },
    chooser,
    target,
  };
}
