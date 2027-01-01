import type { ComponentProps } from "react";
import { useRollMemory } from "../hooks/useRollMemory";
import { PianoRoll } from "../components/PianoRoll";
import { Slots } from "../components/Slots";
import { useFeed } from "../hooks/useFeed";
import { hearOverdubbed } from "../logic/overdubbed";
import { NO_AUDIO } from "../logic/audio";
import { useCarrying } from "../hooks/useCarrying";
import type { Session } from "../hooks/useSession";

const nothing = () => {
  /* 何もしない */
};
const assets: Session["assets"] = {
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
  tables: {
    ask: () => Promise.resolve("stopped"),
    stop: nothing,
    cut: () => Promise.resolve(null),
    pick: () => Promise.resolve(null),
    job: null,
  },
  problem: null,
};
const takes: Session["takes"] = {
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
const slices: Session["slices"] = {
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
  choice: { from: null, channel: null, tempos: null },
  choose: nothing,
  ask: nothing,
  open: nothing,
  aim: nothing,
  close: nothing,
  start: nothing,
  problem: null,
};
const grasp: Session["grasp"] = { drag: null, turn: nothing };

/** 選んだスロットの欄だけを描く。音声ファイルと録音の操作と、つまみのドラッグは、何もしない (画面全体のテストで見る)。 */
export const StillRoll = (
  props: Omit<
    ComponentProps<typeof PianoRoll>,
    "memory" | "assets" | "takes" | "slices" | "midi" | "grasp" | "overdub" | "busy" | "unopened"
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
    overdub={useFeed(hearOverdubbed)}
  />
);

/** 1 本のトラックのスロットだけを描く。クリップを運ぶのは、画面全体のテストで見る。 */
export function StillSlots(props: Omit<ComponentProps<typeof Slots>, "carrying">) {
  const { view, selected, run } = props;
  const carrying = useCarrying({ project: view.project, selected, lifted: null, arrival: null, run, lift: nothing });
  return <Slots {...props} carrying={carrying} />;
}
