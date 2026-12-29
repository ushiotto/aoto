import type { Action } from "../logic/action";
import { whole } from "../logic/onWay";
import {
  liveRuler,
  pressedLine,
  pressRuler,
  pulledRange,
  pullRuler,
  sameRange,
  seekTo,
  setLoop,
  type LoopSpan,
  type RulerHold,
  type Scale,
} from "../logic/songRuler";
import type { TransportSettings } from "../types";
import { boxOf, useLineDrag, type LineDrag, type Pointer } from "./useLineDrag";
import { useOnWay } from "./useOnWay";

export interface RulerHand {
  /** 描く範囲: 引いているところか、離して答えを待っているところか、アプリの範囲。 */
  loop: LoopSpan;
  pulling: boolean;
  press: (e: Pointer) => void;
  handlers: LineDrag<RulerHold>["handlers"];
}

const LOOP = whole<LoopSpan>(sameRange);

/** 曲の目盛りを押す (頭出し)・引く (ループの範囲)。離したときにだけ、1 つ送る。 */
export function useSongRuler(
  { loop, time_signature: signature }: TransportSettings,
  { seen, width }: Pick<Scale, "seen" | "width">,
  run: (action: Action) => void,
): RulerHand {
  const scale: Scale = { seen, width, signature };
  const way = useOnWay("loop", loop, LOOP, run);
  const { drag, grab, handlers } = useLineDrag<LoopSpan, RulerHold>({
    way,
    live: (hold) => liveRuler(hold, way.line, signature),
    to: (hold, e, box) => pullRuler(hold, { x: e.clientX - box.left, fine: e.metaKey }, scale),
    drop: (last) => {
      const range = pulledRange(last, scale);
      if (range !== null) return sameRange(range, way.line) ? null : { to: range, action: setLoop(range, last.end) };
      run(seekTo(pressedLine(last, scale)));
      return null;
    },
  });
  const pulled = drag && pulledRange(drag, scale);
  return {
    loop: pulled ?? way.line,
    pulling: pulled !== null,
    press: (e) => {
      if (e.button === 0) grab(e, pressRuler(e.clientX - boxOf(e).left, scale, way.line));
    },
    handlers,
  };
}
