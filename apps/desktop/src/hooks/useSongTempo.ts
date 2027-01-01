import type { Action } from "../logic/action";
import { addTempo, dropTempo, pullTempo, tempoFlagsIn, tempoNear, type TempoFlag } from "../logic/songPace";
import type { Scale } from "../logic/songRuler";
import { sameTempoChanges, tempoChangesOf } from "../logic/songTempo";
import type { Project, TempoChange } from "../types";
import { useFlagHand, type FlagHand, type FlagKind } from "./useFlagHand";

/** 旗に付ける、変化の拍。 */
export const TEMPO_ATTRIBUTE = "data-tempo-at";

export type TempoHand = FlagHand<TempoChange, TempoFlag>;

const TEMPOS: FlagKind<TempoChange, TempoFlag> = {
  name: "tempos",
  attribute: TEMPO_ATTRIBUTE,
  changesOf: tempoChangesOf,
  same: sameTempoChanges,
  pull: pullTempo,
  drop: dropTempo,
  flags: tempoFlagsIn,
  add: addTempo,
  taken: tempoNear,
};

/** 目盛りの上の、テンポの変化。 */
export const useSongTempo = (project: Project, scale: Scale, run: (action: Action) => void): TempoHand =>
  useFlagHand(TEMPOS, project, scale, run);
