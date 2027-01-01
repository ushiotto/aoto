import { useRef, useState } from "react";
import type { Lane } from "../logic/lane";
import { under } from "../logic/laneBox";
import { isAgain, straightened, type BendPress } from "../logic/laneBend";
import type { Choice } from "../logic/laneChoice";
import { movePoints } from "../logic/laneCommands";
import { bendableUnder, pressBend, type LaneDrag } from "../logic/laneDrag";
import { useKeyTarget } from "./useKeyTarget";
import { boxOf, type Pointer } from "./useLineDrag";
import type { Way } from "./useOnWay";

/** 離したものを送る口。 */
export type LaneWay = Pick<Way<LaneDrag["to"]>, "send">;

export interface LineBend {
  /** 何も掴んでいないポインターの下の、拍と値。 */
  hovered: ReturnType<typeof under> | null;
  /** ⌥ を押しているポインターの下の、曲げられる線の、はじめの点の番号。 */
  under: number | null;
  hover: (e: Pointer | null) => void;
  /**
   * ⌥ を押しながら押した。掴む線がなければ null。2 度続けてなら、まっすぐに戻す: 2 度めの押しは、何も掴まない (引いても、もう 1 段に
   * ならない)。
   */
  press: (e: Pointer) => LaneDrag | null;
  /** 引いた: 次の押しは、2 度めではない。 */
  forget: () => void;
}

const at = (e: Pointer) => ({ x: e.clientX, y: e.clientY });

/** ⌥ を押しながら、点のあいだの線を曲げること。引くのは、点と同じ ({@link useLineDrag})。 */
export function useLineBend(lane: Lane, choice: Choice | null, way: LaneWay): LineBend {
  const [hovered, setHovered] = useState<LineBend["hovered"]>(null);
  const [line, setLine] = useState<number | null>(null);
  const [option, setOption] = useState(false);
  const before = useRef<BendPress | null>(null);
  // ポインターが止まっていても、⌥ を押す・放すと、曲げられることが見える。
  useKeyTarget({ option: setOption }, { active: hovered !== null });
  return {
    hovered,
    under: option ? line : null,
    hover: (e) => {
      setHovered(e && under(lane, at(e), boxOf(e), e.shiftKey));
      setLine(e && bendableUnder(lane, at(e), boxOf(e)));
      setOption(e?.altKey ?? false);
    },
    press: (e) => {
      const next = pressBend(lane, choice, at(e), boxOf(e));
      const now = next && { grip: next.grip, ...at(e), time: e.timeStamp };
      const again = now !== null && isAgain(before.current, now);
      before.current = again ? null : now;
      if (!again || !next?.picked) return next;
      const to = straightened(next.from, next.grip);
      const action = movePoints(next.picked, to);
      if (action !== null) way.send(to, action);
      return null;
    },
    forget: () => {
      before.current = null;
    },
  };
}
