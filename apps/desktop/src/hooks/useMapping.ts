import { useEffect, useEffectEvent, useState } from "react";
import { chosenTarget, MAP_ATTRIBUTE } from "../logic/mapTargets";
import type { View } from "../types";
import type { Midi } from "./useMidi";

/**
 * 割り当てられる部品 (`data-map`) を押したら、部品には届けず、その名前を渡す。割り当てられない部品は、いつもどおり動く
 * (デバイスチェーンを開いて、中のつまみを選べる)。`active` のあいだ、画面全体に印を付ける (src/styles.css)。
 */
function usePick(active: boolean, pick: (name: string) => void): void {
  const press = useEffectEvent((e: Event) => {
    const element = e.target instanceof Element ? e.target.closest(`[${MAP_ATTRIBUTE}]`) : null;
    const name = element?.getAttribute(MAP_ATTRIBUTE) ?? null;
    if (name === null) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.type === "click") pick(name);
  });
  useEffect(() => {
    if (!active) return () => {};
    // 押しはじめをつかむ部品 (つまみ、選択欄) より先に受け取る。選ぶのは `click` (キーボードの Enter / Space でも来る)。
    const early = { capture: true };
    window.addEventListener("pointerdown", press, early);
    window.addEventListener("mousedown", press, early);
    window.addEventListener("click", press, early);
    window.addEventListener("dblclick", press, early);
    document.body.classList.add("mapping");
    return () => {
      window.removeEventListener("pointerdown", press, early);
      window.removeEventListener("mousedown", press, early);
      window.removeEventListener("click", press, early);
      window.removeEventListener("dblclick", press, early);
      document.body.classList.remove("mapping");
    };
  }, [active]);
}

export interface Mapper {
  /** 割り当てるあいだか (画面で始めたか、CLI の `midi-learn` で待っている)。 */
  active: boolean;
  start: () => void;
  /** 終える。待っていれば、それもやめる。 */
  stop: () => void;
  /** 部品を押す代わりに、名前で選ぶ (画面に部品のない先)。 */
  pick: (name: string) => void;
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
  usePick(active, pick);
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
    stop: () => {
      if (started) setStarted(false);
      else stopLearning("shown", view.document);
    },
    pick,
  };
}
