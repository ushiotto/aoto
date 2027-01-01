import { LIMITS } from "../../parameters";
import type { EnvelopeError } from "../../types";
import type { Names } from "./names";
import { foundText, labelOf, midText } from "./values";

/** エンベロープが断られた理由。 */
export function envelopeText(why: EnvelopeError, names: Names): string {
  switch (why.name) {
    case "not_automatable":
      return `${labelOf(why.of.param)}は次のノートから効く値なので、エンベロープでは動かせません`;
    case "only_holds":
      return `${labelOf(why.of.param)}は段で切り替わる値です。どの点も「段」にしてください`;
    case "line_to_off":
      return `${labelOf(why.of.param)}の「オフ」とのあいだに、線は引けません。前の点を「段」にしてください`;
    case "no_points":
      return "エンベロープには、点が 1 つは要ります。無くすなら、エンベロープを消してください";
    case "too_many_points":
      return `エンベロープの点は ${LIMITS.points} 個までです (この操作のあとは ${why.of.found} 個)`;
    case "too_many_envelopes":
      return `エンベロープは、クリップ 1 つ (曲では、トラック 1 本) に ${LIMITS.envelopes} 本までです (この操作のあとは ${why.of.found} 本)`;
    case "out_of_time":
      return `点を置けるのは 0 拍から${midText(why.of.last, "拍")}までです。${foundText(why.of.found, "拍")}には置けません`;
    case "out_of_order":
      return `点は時間の順に、1 つの拍に 1 つです。${foundText(why.of.found, "拍")}の点が、${foundText(why.of.after, "拍")}の点のあとに来ています`;
    case "bend_out_of_range":
      return `線の曲がりは -100 % から 100 % までです (CLI では -1 から 1)。${foundText(why.of.found, "")}にはできません`;
    case "no_envelope":
      return `${names.target(why.of.target)}のエンベロープはありません`;
    case "on_master":
      return "マスターにクリップはありません。マスターの値は、曲の線で動かしてください";
    case "not_on_master":
      return `マスターに、${names.target(why.of.target)}はありません。線で動かせるのは、音量とデバイスのつまみです`;
    case "no_such_point":
      return `点 ${why.of.point} はありません。このエンベロープの点は ${why.of.count} 個です`;
    case "no_such_target": {
      const { target } = why.of;
      return names.goneTarget(target) ?? `エンベロープの先の${names.target(target)}がありません`;
    }
    case "twice":
      return `${names.target(why.of.target)}のエンベロープが 2 つあります`;
    case "unsorted":
      return "エンベロープの並び順が違います";
    default:
      return why satisfies never;
  }
}
