// ラックを直す操作と、できないときのわけ。DOM に依存しない。
//
// わけは、モデル (crates/aoto-core/src/racks.rs) が断るときと同じことを、次に何をすればよいかと一緒に言う
// (答え合わせ: src/test/rackEdits.test.ts)。
import { CHAIN_PARTS, LIMITS, RACK_LIMITS } from "../parameters";
import type { Device, Macro, Rack, RackChain, RackChainId } from "../types";
import type { Intent, IntentCommand, ScreenCommand } from "./action";
import { findHost, pointAt, type ChainHost } from "./host";
import { captionOf, macrosOf } from "./macros";
import { overfull } from "./macroLines";
import { homeOf, membersOf, racksOf } from "./racks";

type On = Pick<ChainHost, "id">;
const at = (host: On, rack: Rack) => ({ track: pointAt(host.id), rack: { id: rack.id } });
const inside = (host: On, rack: Rack, chain: RackChain) => ({ ...at(host, rack), chain: { id: chain.id } });

/** ラックにできる種類で、まだラックの外にあるか。 */
export const canGroup = (host: ChainHost, device: Device): boolean =>
  CHAIN_PARTS[device.kind] === "audio" && homeOf(host, device.id) === null;

/** {@link canGroup} のデバイスを、いまはラックにできないわけ。できるなら null。 */
export function groupRefusal(host: ChainHost, device: Device): string | null {
  if (device.kind === "compressor" && typeof device.key === "number")
    return "ラックの中では、ほかのトラックの音で下げられません。先に Key を外してください";
  return racksOf(host).length < RACK_LIMITS.racks
    ? null
    : `ラックは ${RACK_LIMITS.racks} つまでです。先に、どれかをほどくか、消してください`;
}

/** デバイス 1 つを、チェーン 1 本のラックにする。 */
export const groupDevice = (host: On, { id }: Device): ScreenCommand => ({
  type: "rack_group",
  track: pointAt(host.id),
  first: { id },
  last: { id },
});

/** ほどくと音が変わるので、ほどけないわけと、先にすること。ほどけるなら null。 */
export function ungroupRefusal(host: ChainHost, rack: Rack): string | null {
  const { chains, bypassed = false } = rack;
  if (chains.length > 1)
    return `チェーンが ${chains.length} 本あり、ほどくと音が変わります。先に、1 本だけ残して消してください`;
  const [only] = chains;
  if (only !== undefined && only.gain_db !== 0)
    return "チェーンの音量が 0 dB でないので、ほどくと音が変わります。先に、0 dB にしてください";
  if (only?.muted === true) return "チェーンがミュート中なので、ほどくと音が変わります。先に、ミュートを外してください";
  if (bypassed)
    return "ラックがバイパス中なので、ほどくと中のデバイスが効き始めます。先に、ラックのバイパスを外してください";
  const over = overfull(host, rack);
  return (
    over &&
    `ほどくと、マクロの線が先ごとの線に分かれ、${over.where}の線が ${over.count} 本になります (${LIMITS.envelopes} 本まで)。先に、線を減らしてください`
  );
}

export const ungroupRack = (host: On, rack: Rack): ScreenCommand => ({ type: "rack_ungroup", ...at(host, rack) });
export const removeRack = (host: On, rack: Rack): ScreenCommand => ({ type: "rack_remove", ...at(host, rack) });

/** チェーンをもう足せないわけ。足せるなら null。 */
export const addRefusal = ({ chains }: Rack): string | null =>
  chains.length < RACK_LIMITS.chains ? null : `1 つのラックのチェーンは ${RACK_LIMITS.chains} 本までです`;

export const addChain = (host: On, rack: Rack): ScreenCommand => ({
  type: "rack_chain_add",
  ...at(host, rack),
  name: null,
});

const effectsOf = ({ devices }: ChainHost): number => devices.filter(({ kind }) => kind !== "instrument").length;

/** チェーンを、いまは複製できないわけ。できるなら null。 */
export function duplicateRefusal(host: ChainHost, rack: Rack, { devices }: RackChain): string | null {
  const full = addRefusal(rack);
  if (full !== null) return full;
  if (effectsOf(host) + devices.length > RACK_LIMITS.effects)
    return `デバイスは、音源のほかに ${RACK_LIMITS.effects} 個までです。複製すると、${devices.length} 個増えます`;
  const copied = ({ targets }: Macro) => targets.filter(({ device }) => devices.includes(device)).length;
  const macros = macrosOf(rack);
  const over = macros.findIndex((macro) => macro.targets.length + copied(macro) > RACK_LIMITS.targets);
  const macro = macros[over];
  return macro === undefined
    ? null
    : `${captionOf(macro, over)} の先が、複製のぶんで ${RACK_LIMITS.targets} 個を超えます。先に、どれかを外してください`;
}

export const duplicateChain = (host: On, rack: Rack, chain: RackChain): ScreenCommand => ({
  type: "rack_chain_duplicate",
  ...inside(host, rack, chain),
});

/** `after` にだけある、足したチェーン。 */
export function chainAdded(before: Rack, after?: Rack): RackChainId | null {
  return after?.chains.find(({ id }) => before.chains.every((chain) => chain.id !== id))?.id ?? null;
}

/** チェーンだけは消せないわけと、代わりにすること。消せるなら null。 */
export function chainRemoveRefusal(rack: Rack, chain: RackChain): string | null {
  if (rack.chains.length === 1) return "最後の 1 本は消せません。代わりに、ラックを消すか、ほどいてください";
  return chain.devices.length > 0 && chain.devices.length === membersOf(rack).length
    ? "デバイスのある最後のチェーンは消せません。代わりに、ラックを消してください"
    : null;
}

export const removeChain = (host: On, rack: Rack, chain: RackChain): ScreenCommand => ({
  type: "rack_chain_remove",
  ...inside(host, rack, chain),
});

/** 名前を変える。前後の空白は落とす。空にすると、名前なし。いまと同じなら null。 */
export function renameChain(host: On, rack: Rack, chain: RackChain, typed: string): ScreenCommand | null {
  const name = typed.trim();
  return name === chain.name ? null : { type: "rack_chain_rename", ...inside(host, rack, chain), name };
}

export const setChainGain = (host: On, rack: Rack, chain: RackChain, gain_db: number): IntentCommand => ({
  type: "rack_chain_set_gain",
  ...inside(host, rack, chain),
  gain_db,
});

/** ミュートを裏返す。いまの値から決めるので、続けて 2 度押せば元に戻る。 */
export const toggleChainMute =
  (host: On, rack: Rack, chain: RackChain): Intent =>
  (project) => {
    const now = findHost(project, host.id);
    const own = now && racksOf(now).find(({ id }) => id === rack.id);
    const found = own?.chains.find(({ id }) => id === chain.id);
    return found === undefined
      ? null
      : { type: "rack_chain_set_mute", ...inside(host, rack, chain), muted: !found.muted };
  };

/** ラックのバイパスを裏返す。{@link toggleChainMute} と同じく、いまの値から決める。 */
export const toggleRackBypass =
  (host: On, rack: Rack): Intent =>
  (project) => {
    const now = findHost(project, host.id);
    const found = now && racksOf(now).find(({ id }) => id === rack.id);
    return found ? { type: "rack_set_bypass", ...at(host, rack), bypassed: found.bypassed !== true } : null;
  };

/** 消してよいかの確認。`text` は、見えている言葉、`label` は読み上げの名前。 */
export interface RackAsk {
  text: string;
  label: string;
}
const counted = (count: number) => `(${count} device${count === 1 ? "" : "s"})`;
export const rackAsk = (host: ChainHost, number: number, rack: Rack): RackAsk => {
  const { length } = membersOf(rack);
  return {
    text: `Remove Rack ${number} ${counted(length)}?`,
    label: `${host.name} ラック ${number} を、中のデバイス ${length} 個ごと消しますか`,
  };
};
export const chainAsk = (label: string, number: number, { devices }: RackChain): RackAsk => ({
  text: `Remove chain ${number} ${counted(devices.length)}?`,
  label: `${label} を、中のデバイス ${devices.length} 個ごと消しますか`,
});
