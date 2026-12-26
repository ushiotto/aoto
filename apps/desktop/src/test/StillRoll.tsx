import type { ComponentProps } from "react";
import { PianoRoll } from "../components/PianoRoll";
import type { AssetActions } from "../hooks/useAssets";
import type { Grasp } from "../hooks/useTurn";

const nothing = () => {
  /* 何もしない */
};
const assets: AssetActions = {
  importFile: () => Promise.resolve(false),
  locate: nothing,
  verify: nothing,
  show: nothing,
  problem: null,
};
const grasp: Grasp = { drag: null, turn: nothing };

/** 選んだスロットの欄だけを描く。音声ファイルの操作と、つまみのドラッグは、何もしない (画面全体のテストで見る)。 */
export const StillRoll = (props: Omit<ComponentProps<typeof PianoRoll>, "assets" | "grasp">) => (
  <PianoRoll {...props} assets={assets} grasp={grasp} />
);
