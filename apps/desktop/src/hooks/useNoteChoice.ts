import type { NoteClip } from "../logic/clips";
import { asMarked, everyNote, liveChoice, onlyNote, toggledNote, type NoteChoice } from "../logic/noteChoice";
import type { NoteId } from "../types";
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
  /** ノートのキーを引き受ける属性。欄を囲む要素に付ける。 */
  target: ReturnType<typeof useKeyTarget>;
}

/** ピアノロールで選んでいるノート。画面だけの状態。消えたものは外れ、戻っても選ばれない。Escape で、すべて外す。 */
export function useNoteChoice(clip: NoteClip): NoteHand {
  const [choice, choose] = useBound<NoteChoice>((held) => liveChoice(held, clip));
  const target = useKeyTarget({
    notes: () => choice,
    choose: (next, focus) => {
      choose(next);
      if (focus === "roll") document.querySelector<HTMLElement>("section.roll")?.focus({ preventScroll: true });
    },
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
    target,
  };
}
