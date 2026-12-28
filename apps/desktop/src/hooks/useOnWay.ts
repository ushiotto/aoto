import type { Action, Alone, Ends } from "../logic/action";
import { laidOver, liveOnWay, toldTo, withoutSent, withSent, type OnWay, type Same, type Sent } from "../logic/onWay";
import { useBound } from "./useBound";

/** 離して送ったものを、答えが来るまで重ねた並び。 */
export interface Way<Line> {
  /** 描く並び。押したところに何があるかも、次に動かすもとも、これで決める。 */
  line: Line;
  /** 並びを `to` にする `action` を送る。行く末が決まるまで、`to` を描く。 */
  send: (to: Line, action: Alone) => void;
  /** いま待っているものそれぞれの行く末を、`ends` が返すものにも伝える。 */
  follow: (ends: (one: Sent<Line>) => Ends) => void;
}

/** アプリの並び `line` と、その上に重ねる、答えを待っているもの。`key` は、何の並びか (替わったら、重ねない)。無ければ null。 */
export function useOnWay<Line>(
  key: string | null,
  line: Line,
  same: Same<Line>,
  run: (action: Action) => void,
): Way<Line> {
  const [held, setHeld] = useBound<OnWay<Line>>((own) => liveOnWay(own, key, line, same));
  const sent = held?.sent ?? [];
  const shown = laidOver(line, sent, same);
  return {
    line: shown,
    send(to, action) {
      if (key === null) return;
      const one: Sent<Line> = { from: shown, to, told: [] };
      const settle = () => {
        setHeld((own) => withoutSent(own, one));
      };
      one.told.push({ passed: settle, refused: settle });
      setHeld((own) => withSent(own, key, one));
      run(toldTo(action, one));
    },
    follow(ends) {
      for (const one of sent) one.told.push(ends(one));
    },
  };
}
