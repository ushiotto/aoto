import { useState } from "react";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import {
  cellsOf,
  chosenOn,
  FIRST_NOTE,
  liveChoice,
  lowestFor,
  noteToward,
  shiftPads,
  type Arrow,
  type PadChoice,
} from "../logic/padGrid";
import { playPad, removePad, type Kit } from "../logic/pads";
import type { View } from "../types";
import { useBound } from "./useBound";
import { useKeyTarget } from "./useKeyTarget";
import type { SendAside } from "./useMidi";

/** パッドを聞く依頼を送るところ。断られたわけは、ほかの依頼と同じく、下の帯に出る。 */
export type PadHearing = SendAside;

/**
 * ドラムのトラック `track` の、パッドのマス目: 見えている 16 個、選んでいるマス、キー。選ぶだけでは、何も送らず、何も鳴らさない。
 * マス目はフォーカスを 1 つだけ持つ: 選んだパッドを消しても、フォーカスは同じマスに残る。
 */
export function usePads(view: View, track: Kit, send: PadHearing, run: (action: Action) => void) {
  const [chosen, setChosen] = useBound<PadChoice>((held) => liveChoice(held, track));
  const [lowest, setLowest] = useState(FIRST_NOTE);
  const choice = chosen ?? { track: track.id, note: lowest, pad: null };
  const pad = chosenOn(track, choice);
  const pick = (note: number, layer: number | null = null) => {
    setChosen({ track: track.id, note, pad: layer });
    setLowest(lowestFor(note, lowest));
  };
  const toward = (arrow: Arrow) => () => {
    pick(noteToward(choice.note, arrow));
  };
  const page = (by: 1 | -1) => () => {
    const next = shiftPads(lowest, by);
    if (next === lowest) return;
    setLowest(next);
    // マス目の中の、同じところ。見えないところを選んだままにしない。
    setChosen({ track: track.id, note: next + (choice.note - lowest), pad: null });
  };
  const hear = () => {
    if (pad !== null) void send(() => playPad(view, track, pad));
  };
  const remove = () => {
    if (pad !== null) run(removePad(track, pad));
  };
  const keys = useKeyTarget({
    pick_back: toward("left"),
    pick_next: toward("right"),
    pick_up: toward("up"),
    pick_down: toward("down"),
    next_page: page(1),
    previous_page: page(-1),
    commit: hear,
    remove,
  });
  return {
    lowest,
    cells: cellsOf(view, track, lowest, choice),
    choice,
    pad,
    pick,
    higher: page(1),
    lower: page(-1),
    hear,
    remove,
    keys: { ...keys, ...keyArea("pads") },
  };
}
export type Pads = ReturnType<typeof usePads>;
