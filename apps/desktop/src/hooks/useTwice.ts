import { useRef, type Dispatch, type SetStateAction } from "react";
import { useBound } from "./useBound";

/** これだけ押しても、待っているものは消えない: 組のキーを、もう 1 度押す途中。 */
const MODIFIERS = new Set(["Meta", "Shift", "Alt", "Control", "CapsLock"]);

export interface Twice<Asked> {
  /** 見せて、もう 1 度押すのを待っているもの。 */
  asked: Asked | null;
  ask: Dispatch<SetStateAction<Asked | null>>;
  /** いま押したキーの前に、見せていたもの。押しっぱなしの繰り返しなら null: 2 度めに数えない。 */
  before: () => Asked | null;
  /** キーが押された。待っているものは、同じキーがもう 1 度来なければ、ここで消える。 */
  pressed: (key: string, held: boolean) => void;
}

/** 何かを失うキーを、2 度押して決める。`live` が null を返したら (見せていたものが変わった)、待つのをやめる。 */
export function useTwice<Asked>(live: (asked: Asked) => Asked | null): Twice<Asked> {
  const [asked, ask] = useBound<Asked>(live);
  const before = useRef<Asked | null>(null);
  return {
    asked,
    ask,
    before: () => before.current,
    pressed: (key, held) => {
      if (MODIFIERS.has(key)) return;
      before.current = held ? null : asked;
      if (!held) ask(null);
    },
  };
}
