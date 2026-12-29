import type { ComponentProps } from "react";
import { useRollMemory } from "../hooks/useRollMemory";
import { PianoRoll } from "../components/PianoRoll";
import { Slots } from "../components/Slots";
import { useCarrying } from "../hooks/useCarrying";
import type { AssetActions } from "../hooks/useAssets";
import type { TakeActions } from "../hooks/useTakes";
import type { Grasp } from "../hooks/useTurn";

const nothing = () => {
  /* 何もしない */
};
const assets: AssetActions = {
  importFound: () => Promise.resolve({ at: null }),
  importFile: () => Promise.resolve(false),
  locate: nothing,
  verify: nothing,
  show: nothing,
  problem: null,
};
const takes: TakeActions = {
  record: nothing,
  unstarted: () => null,
  stop: nothing,
  perform: nothing,
  show: nothing,
  putAway: nothing,
  list: null,
  problem: null,
  performing: { start: nothing, stop: nothing, drop: nothing, undo: nothing, putAway: nothing },
};
const grasp: Grasp = { drag: null, turn: nothing };

/** 選んだスロットの欄だけを描く。音声ファイルと録音の操作と、つまみのドラッグは、何もしない (画面全体のテストで見る)。 */
export const StillRoll = (
  props: Omit<ComponentProps<typeof PianoRoll>, "memory" | "assets" | "takes" | "grasp" | "busy" | "unopened">,
) => (
  <PianoRoll
    {...props}
    memory={useRollMemory()}
    busy={false}
    unopened={null}
    assets={assets}
    takes={takes}
    grasp={grasp}
  />
);

/** 1 本のトラックのスロットだけを描く。クリップを運ぶのは、画面全体のテストで見る。 */
export function StillSlots(props: Omit<ComponentProps<typeof Slots>, "carrying">) {
  const { view, selected, run } = props;
  const carrying = useCarrying({ project: view.project, selected, lifted: null, arrival: null, run, lift: nothing });
  return <Slots {...props} carrying={carrying} />;
}
