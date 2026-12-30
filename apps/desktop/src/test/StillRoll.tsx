import type { ComponentProps } from "react";
import { useRollMemory } from "../hooks/useRollMemory";
import { PianoRoll } from "../components/PianoRoll";
import { Slots } from "../components/Slots";
import { NO_AUDIO } from "../logic/audio";
import { useCarrying } from "../hooks/useCarrying";
import type { AssetActions } from "../hooks/useAssets";
import type { SliceActions } from "../hooks/useSlices";
import type { TakeActions } from "../hooks/useTakes";
import type { Grasp } from "../hooks/useTurn";

const nothing = () => {
  /* 何もしない */
};
const assets: AssetActions = {
  importSeveral: () => Promise.resolve(false),
  importFound: () => Promise.resolve({ at: null }),
  importFile: () => Promise.resolve(false),
  locate: nothing,
  verify: nothing,
  tidy: nothing,
  importDropped: nothing,
  refuse: nothing,
  closeBehind: nothing,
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
const slices: SliceActions = {
  held: new Map(),
  keep: nothing,
  ask: () => Promise.resolve(null),
  cut: () => Promise.resolve(null),
  sound: { send: () => Promise.resolve({ sent: false }), audio: NO_AUDIO },
  end: null,
  putAway: nothing,
};
const midi: ComponentProps<typeof PianoRoll>["midi"] = {
  source: null,
  choice: { from: null, channel: null },
  choose: nothing,
  ask: nothing,
  open: nothing,
  aim: nothing,
  close: nothing,
  start: nothing,
  problem: null,
};
const grasp: Grasp = { drag: null, turn: nothing };

/** 選んだスロットの欄だけを描く。音声ファイルと録音の操作と、つまみのドラッグは、何もしない (画面全体のテストで見る)。 */
export const StillRoll = (
  props: Omit<
    ComponentProps<typeof PianoRoll>,
    "memory" | "assets" | "takes" | "slices" | "midi" | "grasp" | "busy" | "unopened"
  >,
) => (
  <PianoRoll
    {...props}
    memory={useRollMemory()}
    midi={midi}
    busy={false}
    unopened={null}
    assets={assets}
    takes={takes}
    slices={slices}
    grasp={grasp}
  />
);

/** 1 本のトラックのスロットだけを描く。クリップを運ぶのは、画面全体のテストで見る。 */
export function StillSlots(props: Omit<ComponentProps<typeof Slots>, "carrying">) {
  const { view, selected, run } = props;
  const carrying = useCarrying({ project: view.project, selected, lifted: null, arrival: null, run, lift: nothing });
  return <Slots {...props} carrying={carrying} />;
}
