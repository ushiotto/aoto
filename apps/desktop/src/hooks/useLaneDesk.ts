import type { Action } from "../logic/action";
import type { Lane } from "../logic/lane";
import { useLane, type LaneHand } from "./useLane";
import { useLaneTyping, type LaneTyping } from "./useLaneTyping";
import { useLaneWay } from "./useLaneWay";

/** 開いている線 1 つを、手で直すところ。クリップの線も、曲の線も、これを使う。 */
export interface LaneDesk {
  /** 答えを待っているものを重ねた線。 */
  lane: Lane;
  hand: LaneHand;
  typing: LaneTyping;
  /** 線を消す。 */
  clear: () => void;
}

export function useLaneDesk(known: Lane, run: (action: Action) => void): LaneDesk {
  const { lane, way, clear } = useLaneWay(known, run);
  const typing = useLaneTyping(lane, run);
  return { lane, typing, clear, hand: useLane(lane, typing.begin, way) };
}
