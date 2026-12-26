import type { Action } from "../logic/action";
import { carryOf, carryWords, type Carry } from "../logic/clipMoves";
import type { Picked } from "../logic/picked";
import type { Project } from "../types";
import { useClipDrag, type ClipDragging } from "./useClipDrag";
import { useKeyTarget } from "./useKeyTarget";

export interface Carrying extends Omit<ClipDragging, "drag"> {
  /** 運んでいるクリップと、いまの行き先。運んでいなければ null。 */
  carry: Carry | null;
  /** 読み上げる言葉。運んでいなければ空。 */
  words: string;
}

interface Props extends Pick<Picked, "selected" | "lifted"> {
  project: Project;
  run: (action: Action) => void;
  lift: (lifted: null) => void;
}

/** クリップを運ぶ 2 つの道 (ドラッグと、⌘X / ⌘C で持つ) を、1 つの「運んでいるもの」にする。持っているあいだの Escape は、放す。 */
export function useCarrying({ project, selected, lifted, run, lift }: Props): Carrying {
  const { drag, ...dragging } = useClipDrag(project, run);
  useKeyTarget(
    {
      cancel: () => {
        lift(null);
      },
    },
    { active: lifted !== null },
  );
  const carry = carryOf(project, drag, lifted, selected);
  return { ...dragging, carry, words: carryWords(carry) };
}
