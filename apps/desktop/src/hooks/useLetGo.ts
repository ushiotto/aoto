import type { Action, Alone } from "../logic/action";
import { useBound } from "./useBound";

/**
 * 離して送ったドラッグを、答えが来るまで持っておく: 行き先の印が、離したとたんに消えて、答えで急に移って見えない。運んでも並びの姿が
 * 替わらないもの (クリップ、デバイス、ラック) のためのもの。替わるものは src/hooks/useLineDrag.ts。
 *
 * `live` は、まだ見せていてよいか。答えが届いたか、ほかの誰かが変えて、行き先がそのままではなくなったら null。
 */
export function useLetGo<Drag>(
  live: (drag: Drag) => Drag | null,
  run: (action: Action) => void,
): [Drag | null, (drag: Drag, action: Alone) => void] {
  const [waiting, setWaiting] = useBound<Drag>(live);
  const letGo = (drag: Drag, action: Alone) => {
    // そのあいだに、次のものを離しているかもしれない。
    const settle = () => {
      setWaiting((own) => (own === drag ? null : own));
    };
    setWaiting(drag);
    run({
      ...action,
      passed(view) {
        settle();
        action.passed?.(view);
      },
      refused(sent) {
        settle();
        action.refused?.(sent);
      },
    });
  };
  return [waiting, letGo];
}
