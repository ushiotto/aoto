import { LIMITS, PAD_LIMITS } from "../../parameters";
import type { NoRackChain, PadError } from "../../types";
import { noteName } from "../rollMath";
import type { Names } from "./names";
import { allowedText, labelOf, longName } from "./values";

const NO_CHAIN: Readonly<Record<NoRackChain, string>> = {
  no_rack:
    "音源のすぐうしろにラックがないので、パッドの行き先のチェーンを選べません。先に、そこへラックを置いてください",
  no_such_chain: "音源のすぐうしろのラックに、そのチェーンはありません",
};

/** ドラムのパッドが断られた理由。 */
export function padText(why: PadError, names: Names): string {
  switch (why.name) {
    case "too_many":
      return `パッドは ${PAD_LIMITS.pads} 個までです。足す前に、1 つ消してください`;
    case "note":
      return `${names.pad(why.of.pad)}のノートは 0 から 127 です`;
    case "strength":
      return `${names.pad(why.of.pad)}の強さは 1 から 127 で、弱いほうを先にします`;
    case "long_name":
      return longName(names.pad(why.of.pad), LIMITS.pad_name_bytes);
    case "value":
      return `${names.pad(why.of.pad)}の${labelOf(why.of.param)}は ${allowedText(why.of.param)}です`;
    case "taken": {
      const { pad, note, low, high } = why.of;
      return `${noteName(note)} の強さ ${low}〜${high} は、${names.pad(pad)}がもう鳴らしています。別のノートか、重ならない強さにしてください`;
    }
    case "disordered":
      return "パッドの並び順が違います";
    case "no_chain":
      return `${names.pad(why.of.pad)}の行き先のチェーンが、このトラックのラックにありません`;
    case "other_rack":
      return NO_CHAIN[why.of.problem];
    case "no_instrument":
      return "パッドがあるのは、音源のあるトラックだけです";
    default:
      return why satisfies never;
  }
}
