import type { Action, Alone, Ends } from "../logic/action";
import { laidOver, liveOnWay, toldTo, withoutSent, withSent, type OnWay, type Parts, type Sent } from "../logic/onWay";
import { useBound } from "./useBound";

/** 離して送ったものを、答えが来るまで重ねた並び。 */
export interface Way<Line, Part = Line> {
  /** 描く並び。押したところに何があるかも、次に動かすもとも、これで決める。 */
  line: Line;
  /** `to` の姿にする `action` を送る。行く末が決まるまで、`to` を描く。 */
  send: (to: Part, action: Alone) => void;
  /** いま待っているものそれぞれの行く末を、`ends` が返すものにも伝える。 */
  follow: (ends: (one: Sent<Part>) => Ends) => void;
}

/** アプリの並び `line` と、その上に重ねる、答えを待っているもの。`key` は、何の並びか (替わったら、重ねない)。無ければ null。 */
export function useOnWay<Line, Part = Line>(
  key: string | null,
  line: Line,
  parts: Parts<Line, Part>,
  run: (action: Action) => void,
): Way<Line, Part> {
  const [held, setHeld] = useBound<OnWay<Part>>((own) => liveOnWay(own, key, line, parts));
  const sent = held?.sent ?? [];
  const shown = laidOver(line, sent, parts);
  return {
    line: shown,
    send(to, action) {
      const from = parts.own(shown, to);
      if (key === null || from === undefined) return;
      const one: Sent<Part> = { from, to, told: [] };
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
