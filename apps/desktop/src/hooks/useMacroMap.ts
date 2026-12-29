import { useEffect } from "react";
import type { Action } from "../logic/action";
import type { ChainHost } from "../logic/host";
import { macrosOf } from "../logic/macros";
import { addTargetRefusal, mapMacro, targetGroups } from "../logic/macroTargets";
import { askedOf, endedText } from "../logic/pressOwner";
import type { MacroId, Rack } from "../types";
import { PRESSES, useChooser, usePressOwner } from "./usePresses";

export interface MacroMap {
  /** 先を選んでいるマクロ。選んでいなければ null。 */
  mapping: MacroId | null;
  start: (macro: MacroId) => void;
  stop: () => void;
  /** 始めたために終わったもの (LFO の Map、MIDI の割り当て) のことわり。 */
  ended: string;
}

const start = (macro: MacroId) => {
  PRESSES.startMap({ kind: "macro", macro });
};

/** `macro` の Map なら、終える。もう別のマクロ (ほかのラックのものも) に替わっていれば、何もしない。 */
const leave = (macro: MacroId) => {
  const now = askedOf(PRESSES.now().mode);
  if (now?.kind === "macro" && now.macro === macro) PRESSES.leaveMap("macro");
};

/**
 * 「Map」: 押しているあいだ、同じラックの中のつまみを押すと、そのマクロの先になる。もう先のつまみなら、何も変えずに終えて、その行へ移る
 * (`reveal`)。選んでいることは src/logic/pressOwner.ts が持つ。`opened` は、設定を開いているもの: たたむか、マクロが消えるか、先が上限まで来たら終わる。
 */
export function useMacroMap(
  host: ChainHost,
  rack: Rack,
  opened: MacroId | null,
  run: (action: Action) => void,
  reveal: (key: string) => void,
): MacroMap {
  const owning = usePressOwner();
  const { mode } = owning;
  const begun = askedOf(mode);
  const asked = begun?.kind === "macro" ? begun.macro : null;
  const own = macrosOf(rack).find(({ id }) => id === asked);
  const macro = macrosOf(rack).find((one) => one.id === asked && one.id === opened && addTargetRefusal(one) === null);
  const mapping = macro?.id ?? null;
  const options = macro === undefined ? [] : targetGroups(host, rack, macro).flatMap((group) => group.options);
  const names = options.map(({ map }) => map).join(" ");
  // 自分のラックのマクロなのに、続けられない。
  const stuck = own !== undefined && macro === undefined ? own.id : null;
  useEffect(() => {
    if (stuck !== null) leave(stuck);
  }, [stuck]);
  useEffect(() => {
    if (mapping !== null && mode.kind === "macro") PRESSES.offer(new Set(names.split(" ")));
  }, [mapping, mode, names]);
  // マクロが消えたか、欄ごと消えた。
  useEffect(
    () => () => {
      if (mapping !== null) leave(mapping);
    },
    [mapping],
  );
  useChooser(mapping === null ? null : "macro", (name) => {
    const option = options.find(({ map }) => map === name);
    if (option === undefined || macro === undefined) return;
    if (option.mine) {
      PRESSES.stop();
      reveal(option.key);
    } else run(mapMacro(host, macro.id, option));
  });
  return { mapping, start, stop: PRESSES.stop, ended: mapping === null ? "" : endedText(owning, "macro") };
}
