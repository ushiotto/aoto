import type { Aftermath } from "../src/types";

/** 何も起きていない編集の答え。前の編集のものを消す。種類を足したら、ここに書くまで型が通らない。 */
export const NO_AFTERMATH: Required<Aftermath> = {
  dropped_envelopes: [],
  dropped_macro_targets: [],
  dropped_mappings: [],
  stayed_targets: [],
};
