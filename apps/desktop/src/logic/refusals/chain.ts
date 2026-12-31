import { LIMITS, RACK_LIMITS } from "../../parameters";
import type { ChainError } from "../../types";

/** デバイスの並びが断られた理由。 */
export function chainText(why: ChainError): string {
  switch (why.name) {
    case "instrument_is_fixed":
      return "トラックの音源は、いつも 1 つです。足す・消す・動かす・バイパスすることはできません。音は、音源のつまみで選んでください";
    case "full":
      return `デバイスは、音源のほかに ${RACK_LIMITS.effects} 個までです。足す前に、1 つ消してください`;
    case "too_many_histories":
      return `ディレイ・リバーブ・コーラスは、プロジェクト全体で ${LIMITS.histories} 個までです。リターンに 1 つ置いて、センドで分け合ってください`;
    case "no_such_position":
      return "エフェクトは、そこには置けません。置けるのは、音源のうしろです";
    case "no_such_note_position":
      return "ノートのデバイスは、そこには置けません。置けるのは、音源の前です";
    case "no_place_for_notes":
      return "ノートのデバイスを置けるのは、音源のあるトラックだけです";
    case "no_instrument":
      return "トラックに、鳴る音源がありません";
    case "out_of_order":
      return "デバイスの並び順が違います。ノートのデバイス、音源、エフェクトの順です";
    case "no_place_for_instrument":
      return "音源があるのはトラックだけです。リターン・グループ・マスターには置けません";
    default:
      return why satisfies never;
  }
}
