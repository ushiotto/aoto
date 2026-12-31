import { useEffect } from "react";
import type { Action } from "../logic/action";
import { addTarget, addTargetRefusal, lfosOf } from "../logic/lfo";
import { targetGroups } from "../logic/lfoTargets";
import type { LineHost } from "../logic/lineHost";
import { askedOf, endedText } from "../logic/pressOwner";
import type { LfoId, View } from "../types";
import { PRESSES, useChooser, usePressOwner } from "./usePresses";

export interface LfoMap {
  /** 先を選んでいる LFO。選んでいなければ null。 */
  mapping: LfoId | null;
  start: (lfo: LfoId) => void;
  stop: () => void;
  /** 始めたために終わったもの (MIDI の割り当て) のことわり。 */
  ended: string;
}

const start = (lfo: LfoId) => {
  PRESSES.startMap({ kind: "lfo", lfo });
};

/**
 * 「Map」: 押しているあいだ、このトラック (かマスター) のつまみを押すと、その LFO の先になる。もう動かしているつまみなら、何も変えずに終えて、その札へ移る。
 * 選んでいることは src/logic/pressOwner.ts が持つ。LFO が消えた、先が上限まで来た、別のトラックや文書を開いたら (欄ごと消える) 終わる。
 */
export function useLfoMap(
  { project }: View,
  track: LineHost,
  run: (action: Action) => void,
  reveal: (lfo: LfoId, key: string) => void,
): LfoMap {
  const owning = usePressOwner();
  const { mode } = owning;
  const begun = askedOf(mode);
  const asked = begun?.kind === "lfo" ? begun.lfo : null;
  const found = lfosOf(track).find(({ id }) => id === asked);
  const lfo = found !== undefined && addTargetRefusal(found) === null ? found : undefined;
  const options = lfo === undefined ? [] : targetGroups(project, track, lfo).flatMap((group) => group.options);
  const names = options.map(({ map }) => map).join(" ");
  const gone = asked !== null && lfo === undefined;
  useEffect(() => {
    if (gone) PRESSES.leaveMap("lfo");
  }, [gone]);
  useEffect(() => {
    if (mode.kind === "lfo") PRESSES.offer(new Set(names.split(" ")));
  }, [mode, names]);
  useEffect(
    () => () => {
      PRESSES.leaveMap("lfo");
    },
    [],
  );
  useChooser("lfo", (name) => {
    const option = options.find(({ map }) => map === name);
    if (option === undefined || lfo === undefined) return;
    if (option.moved) {
      PRESSES.stop();
      reveal(lfo.id, option.key);
    } else run(addTarget({ track: track.id, lfo: lfo.id }, option.target));
  });
  return { mapping: lfo?.id ?? null, start, stop: PRESSES.stop, ended: endedText(owning, "lfo") };
}
