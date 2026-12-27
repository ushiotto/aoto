import { useEffect } from "react";
import { chosenTarget } from "../logic/mapTargets";
import { endedText } from "../logic/pressOwner";
import type { View } from "../types";
import type { Midi } from "./useMidi";
import { PRESSES, usePressOwner } from "./usePresses";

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

/** 画面での割り当ての欄: 始めたら、部品を押して選び、つまみを動かす。続けていくつでも割り当てられる。 */
export function useMapping(view: View, { learn }: Midi): Mapper {
  const owning = usePressOwner();
  // 欄を閉じても、別の面に替えても、待ったままにしない (あとでつまみを動かしたとき、知らないうちに割り当てが増える)。
  useEffect(() => PRESSES.showPanel(), []);
  return {
    active: owning.mode.kind === "midi",
    start: PRESSES.startMidi,
    stop: PRESSES.stop,
    pick: (name) => {
      const target = chosenTarget(view.project, name);
      if (target !== null) learn(target, view.document);
    },
    ended: endedText(owning, "midi"),
  };
}
