import type { Action } from "../logic/action";
import { addTarget, addTargetRefusal, lfosOf, targetGroups } from "../logic/lfo";
import type { DocumentId, LfoId, Track, View } from "../types";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import { usePick } from "./usePick";

export interface LfoMap {
  /** 先を選んでいる LFO。選んでいなければ null。 */
  mapping: LfoId | null;
  start: (lfo: LfoId) => void;
  stop: () => void;
  /** 始めたために終わったもの (MIDI の割り当て) のことわり。 */
  ended: string;
}

/**
 * 「Map」: 押しているあいだ、このトラックのつまみを押すと、その LFO の先になる。もう動かしているつまみなら、何も変えずに終えて、その札へ移る。
 * Escape、LFO が消えた、先が上限まで来た、別の文書になったら終わる (別のトラックを開くと、欄ごと消える)。
 */
export function useLfoMap(
  view: View,
  track: Track,
  run: (action: Action) => void,
  reveal: (lfo: LfoId, key: string) => void,
): LfoMap {
  const { project, document } = view;
  const find = (id: LfoId) => lfosOf(track).find((lfo) => lfo.id === id);
  const [held, setHeld] = useBound<{ lfo: LfoId; document: DocumentId }>((begun) => {
    const lfo = find(begun.lfo);
    return begun.document === document && lfo !== undefined && addTargetRefusal(lfo) === null ? begun : null;
  });
  const lfo = held === null ? undefined : find(held.lfo);
  const options = lfo === undefined ? [] : targetGroups(project, track, lfo).flatMap((group) => group.options);
  const stop = () => {
    setHeld(null);
  };
  const ended = usePick({
    who: "lfo",
    active: lfo !== undefined,
    names: new Set(options.map(({ map }) => map)),
    pick: (name) => {
      const option = options.find(({ map }) => map === name);
      if (option === undefined || lfo === undefined) return;
      if (option.moved) {
        stop();
        reveal(lfo.id, option.key);
      } else run(addTarget({ track: track.id, lfo: lfo.id }, option.target));
    },
    stop,
  });
  useKeyTarget({ cancel: stop }, { active: lfo !== undefined });
  return {
    mapping: lfo?.id ?? null,
    start: (id) => {
      setHeld({ lfo: id, document });
    },
    stop,
    ended,
  };
}
