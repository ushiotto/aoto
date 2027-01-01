import type { Action } from "../logic/action";
import type { Scale } from "../logic/songRuler";
import { addChange, changesOf, dropSignature, flagsIn, pullFlag, sameChanges, type Flag } from "../logic/songSignature";
import type { Project, SignatureChange } from "../types";
import { useFlagHand, type FlagHand, type FlagKind } from "./useFlagHand";

/** 旗に付ける、変化の拍。 */
export const FLAG_ATTRIBUTE = "data-signature-at";

export type SignatureHand = FlagHand<SignatureChange, Flag>;

const SIGNATURES: FlagKind<SignatureChange, Flag> = {
  name: "signatures",
  attribute: FLAG_ATTRIBUTE,
  changesOf,
  same: sameChanges,
  pull: pullFlag,
  drop: dropSignature,
  flags: ({ seen, width, meter }, changes, hold) => flagsIn(seen, width, meter, changes, hold),
  add: addChange,
  taken: (changes, at) => changes.find((one) => one.at === at)?.at,
};

/** 目盛りの上の、拍子の変化。 */
export const useSongSignature = (project: Project, scale: Scale, run: (action: Action) => void): SignatureHand =>
  useFlagHand(SIGNATURES, project, scale, run);
