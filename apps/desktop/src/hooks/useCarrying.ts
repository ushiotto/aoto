import type { Action } from "../logic/action";
import { carryOf, carryWords, landingName, markOf, type Carry, type SlotMark } from "../logic/clipMoves";
import { arrivalMark, type Arrival } from "../logic/foundDrag";
import type { Picked } from "../logic/picked";
import type { Project, Scene, Track } from "../types";
import { useClipDrag, type ClipDragging } from "./useClipDrag";
import { useKeyTarget } from "./useKeyTarget";

export interface Carrying extends Omit<ClipDragging, "drag"> {
  /** 運んでいるクリップと、いまの行き先。運んでいなければ null。 */
  carry: Carry | null;
  /** スロットに重ねて見せること。 */
  markAt: (track: Track, scene: Scene) => SlotMark | null;
  /** 行き先のスロットに出す文字。 */
  label: string;
  /** 読み上げる言葉。運んでいなければ空。 */
  words: string;
}

export interface CarryProps extends Pick<Picked, "selected" | "lifted"> {
  project: Project;
  /** 音を探す欄の一覧から運んでいる音。なければ null。 */
  arrival: Arrival | null;
  run: (action: Action) => void;
  lift: (lifted: null) => void;
}

/** クリップを運ぶ 2 つの道 (ドラッグと、⌘X / ⌘C で持つ) と、一覧から運んでいる音を、1 つの「運んでいるもの」にする。持っているあいだの Escape は、放す。 */
export function useCarrying({ project, arrival, selected, lifted, run, lift }: CarryProps): Carrying {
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
  const label = arrival?.label ?? (carry === null ? "" : landingName(carry));
  return {
    ...dragging,
    carry,
    // 一覧から音を運んでいるあいだは、そのことだけを見せる。
    markAt: (track, scene) => (arrival === null ? markOf(carry, track, scene) : arrivalMark(arrival, track, scene)),
    label,
    words: arrival?.words ?? carryWords(carry),
  };
}
