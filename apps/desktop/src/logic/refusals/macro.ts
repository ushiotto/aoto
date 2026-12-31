import { LIMITS, RACK_LIMITS } from "../../parameters";
import type { RackError } from "../../types";
import type { Names } from "./names";
import { allowedText, labelOf, longName } from "./values";

/** ラックの理由のうち、マクロのもの。 */
export type MacroReason = Extract<RackError, { name: `${string}macro${string}` }>;

/** マクロが断られた理由。 */
export function macroText(why: MacroReason, names: Names): string {
  switch (why.name) {
    case "too_many_macros":
      return `マクロは、ラック 1 つに ${RACK_LIMITS.macros} 個までです`;
    case "too_many_macro_targets":
      return `${names.macro(why.of.id)}の先は ${RACK_LIMITS.targets} 個までです`;
    case "long_macro_name":
      return longName(names.macro(why.of.id), LIMITS.macro_name_bytes);
    case "macro_value":
      return `${names.macro(why.of.id)}の値は 0 から 1 です`;
    case "macro_outside":
      return `${names.macro(why.of.id)}が動かせるのは、同じラックの中のデバイスだけです。${names.device(why.of.device)}は外にあります`;
    case "macro_param":
      return `${names.device(why.of.device)}に${labelOf(why.of.param)}がないので、${names.macro(why.of.id)}では動かせません`;
    case "macro_not_linear":
      return `${labelOf(why.of.param)}は段で切り替わる値なので、マクロでは動かせません`;
    case "macro_range":
      return `${names.macro(why.of.id)}が${labelOf(why.of.param)}を動かす幅は、${allowedText(why.of.param)}の中にしてください`;
    case "macro_not_mapped":
      return `${names.macro(why.of.id)}は、${names.device(why.of.device)}の${labelOf(why.of.param)}を動かしていません`;
    case "macro_unsorted":
      return `${names.macro(why.of.id)}の先の並び順が違うか、同じ先が 2 つあります`;
    case "macro_contested":
      return `${names.device(why.of.device)}の${labelOf(why.of.param)}は、もう別のマクロが動かしています。1 つのつまみを動かせるマクロは 1 つです`;
    default:
      return why satisfies never;
  }
}
