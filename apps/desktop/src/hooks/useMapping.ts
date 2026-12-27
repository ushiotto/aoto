import { useEffect, useEffectEvent, useState } from "react";
import { chosenTarget } from "../logic/mapTargets";
import type { View } from "../types";
import type { Midi } from "./useMidi";
import { usePick } from "./usePick";

export interface Mapper {
  /** 割り当てるあいだか (画面で始めたか、CLI の `midi-learn` で待っている)。 */
  active: boolean;
  start: () => void;
  /** 終える。待っていれば、それもやめる。 */
  stop: () => void;
  /** 部品を押す代わりに、名前で選ぶ (画面に部品のない先)。 */
  pick: (name: string) => void;
  /** 始めたために終わったもの (LFO の Map) のことわり。なければ空。 */
  ended: string;
}

/** 画面での割り当て: 始めたら、部品を押して選び、つまみを動かす。続けていくつでも割り当てられる。 */
export function useMapping(view: View, { status, learn, stopLearning }: Midi): Mapper {
  const [started, setStarted] = useState(false);
  const active = started || (status !== null && status.learning !== null);
  const pick = (name: string) => {
    const target = chosenTarget(view.project, name);
    if (target !== null) learn(target, view.document);
  };
  const cancel = useEffectEvent(() => {
    stopLearning("own", view.document);
  });
  const stop = () => {
    if (started) setStarted(false);
    else stopLearning("shown", view.document);
  };
  const ended = usePick({ who: "midi", active, names: null, pick, stop });
  // 欄を閉じても、別の面に替えても、待ったままにしない (あとでつまみを動かしたとき、知らないうちに割り当てが増える)。
  useEffect(() => {
    if (!started) return () => {};
    return () => {
      cancel();
    };
  }, [started]);
  return {
    active,
    start: () => {
      setStarted(true);
    },
    stop,
    pick,
    ended,
  };
}
