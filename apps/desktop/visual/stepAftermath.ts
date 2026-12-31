import type { Aftermath } from "../src/types";

/** 何も起きていない編集の答え。前の編集のものを消す。種類を足したら、ここに書くまで型が通らない。 */
const NO_AFTERMATH: Required<Aftermath> = {
  dropped_envelopes: [],
  dropped_macro_targets: [],
  dropped_mappings: [],
  stayed_targets: [],
  dropped_pads: [],
  returned_pads: [],
  unchained_pads: [],
  chain_hearing: [],
  removed_time: [],
  short_bars: [],
};

/** 台本の 1 手の答えに入れる、その編集があとに残したこと。 */
export const aftermathOf = (step: { aftermath?: Aftermath }): Aftermath => ({ ...NO_AFTERMATH, ...step.aftermath });
