import { LIMITS, RACK_LIMITS } from "../../parameters";
import type { RackError } from "../../types";
import { macroText, type MacroReason } from "./macro";
import type { Names } from "./names";
import { longName, volumeRange } from "./values";

const isOfMacro = (why: RackError): why is MacroReason => why.name.includes("macro");

/** ラックが断られた理由。 */
export function rackText(why: RackError, names: Names): string {
  if (isOfMacro(why)) return macroText(why, names);
  switch (why.name) {
    case "keyed":
      return `${names.device(why.of.device)}はラックの中なので、鍵を付けられません。コンプレッサーをラックの外に出してください`;
    case "not_an_effect":
    case "not_grouped":
      return `${names.device(why.of.device)}は、ラックに入れられません。入れられるのはエフェクトだけです`;
    case "no_such_device":
      return `${names.rack(why.of.rack)}のデバイスが、デバイスチェーンにありません`;
    case "twice":
      return `${names.device(why.of.device)}が、ラックの 2 か所に入っています`;
    case "apart":
      return `${names.rack(why.of.rack)}のデバイスが、続けて並んでいません`;
    case "empty":
      return `${names.rack(why.of.rack)}に、デバイスがありません。1 つは要ります`;
    case "gain":
      return `${names.chain(why.of.chain)}の音量は ${volumeRange()}です`;
    case "too_many_racks":
      return `ラックは、デバイスチェーン 1 つに ${RACK_LIMITS.racks} 個までです`;
    case "too_many_chains":
      return `チェーンは、ラック 1 つに ${RACK_LIMITS.chains} 本までです`;
    case "long_name":
      return longName(names.chain(why.of.chain), LIMITS.chain_name_bytes);
    case "rack_in_rack":
      return `ラックの中に、ラックは入れられません。${names.rack(why.of.inside)}の前か、うしろに置いてください`;
    case "inside":
      return `そこは${names.rack(why.of.rack)}の中です。入れるチェーンを選ぶか、ラックの前かうしろに置いてください`;
    case "leaves":
      return `${names.device(why.of.device)}は${names.rack(why.of.rack)}のチェーンの中です。同じチェーンの中で動かすか、行き先のチェーンを選んでください`;
    case "disordered":
      return "ラックの並び順が、デバイスチェーンと違います";
    case "backwards":
      return "まとめる範囲の、始まりと終わりが逆です";
    case "grouped":
      return `${names.device(why.of.device)}は、もう${names.rack(why.of.rack)}に入っています。ラックの中に、ラックは入れられません`;
    case "keyed_already":
      return `${names.device(why.of.device)}には鍵があるので、ラックに入れられません。先に鍵を外すか、ラックの外に残してください`;
    case "parallel":
      return `チェーンが ${why.of.chains} 本あるので、ほどくと音が変わります。先に、1 本だけにしてください`;
    case "not_at_unity":
      return "チェーンの音量が 0 dB でないので、ほどくと音が変わります。先に、0 dB にしてください";
    case "silenced":
      return "チェーンがミュート中なので、ほどくと音が変わります。先に、ミュートを外してください";
    case "bypassed":
      return "ラックがバイパス中なので、ほどくと中のデバイスが効き始めます。先に、ラックのバイパスを外すか、ラックごと消してください";
    case "too_many_lines":
      return `ほどくと、マクロの線が先ごとの線に分かれて、クリップ 1 つか曲の線が ${why.of.found} 本になります (${LIMITS.envelopes} 本まで)。先に、線を減らしてください`;
    case "only_chain":
      return "最後のチェーンは消せません。代わりに、ラックを消してください";
    case "last_devices":
      return "デバイスのある最後のチェーンは消せません。代わりに、ラックを消してください";
    case "beyond":
      return `そこは${names.chain(why.of.chain)}の中ではありません`;
    case "last_out":
      return `${names.rack(why.of.rack)}の最後のデバイスです。ラックをほどくか、ラックごと消してください`;
    default:
      return why satisfies never;
  }
}
