import { LIMITS } from "../../parameters";
import type { FoundRate, LfoError } from "../../types";
import { LFO_NAMES } from "../lfo";
import type { Names } from "./names";
import { foundText, refusedValue, shareText } from "./values";

const rateText = (rate: FoundRate): string =>
  "beats" in rate ? foundText(rate.beats, "拍") : foundText(rate.hz, "Hz");

/** LFO が断られた理由。 */
export function lfoText(why: LfoError, names: Names): string {
  switch (why.name) {
    case "rate": {
      const [short, long] = LIMITS.lfo_beats;
      const [slow, fast] = LIMITS.lfo_hz;
      return `LFO の${LFO_NAMES.rate}は、1 周 ${short}〜${long} 拍か、${slow}〜${fast} Hz です。${refusedValue(rateText(why.of.rate))}`;
    }
    case "phase":
      return `LFO の${LFO_NAMES.phase}は 0 から 100 % です。${refusedValue(shareText(why.of.found))}`;
    case "depth":
      return `LFO の${LFO_NAMES.depth}は -100 から 100 % です。${refusedValue(shareText(why.of.found))}`;
    case "not_linear":
      return `${names.target(why.of.target)}は、LFO では動かせません。段で切り替わるか、次のノートから効く値です`;
    case "not_of_notes":
      return `${names.target(why.of.target)}は、ノートの頭から始まる LFO では動かせません。動かせるのは、鳴っている音にも効く音源の値だけです`;
    case "no_notes":
      return "マスターにはノートがないので、LFO はノートの頭から始められません";
    case "too_many":
      return `LFO は、トラック 1 本 (マスターも) に ${LIMITS.lfos} 個までです`;
    case "too_many_targets":
      return `LFO の先は ${LIMITS.lfo_targets} 個までです`;
    case "no_target":
      return `この LFO は、${names.target(why.of.target)}を動かしていません`;
    case "no_such_target": {
      const { target } = why.of;
      return names.goneTarget(target) ?? `LFO の先の${names.target(target)}が、もうありません`;
    }
    case "unsorted":
      return "LFO の先の並び順が違うか、同じ先が 2 つあります";
    default:
      return why satisfies never;
  }
}
