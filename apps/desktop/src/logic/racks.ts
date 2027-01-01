// ラック (並列のチェーン) の見せ方と、中のデバイスの動ける範囲。DOM に依存しない。
//
// 動ける範囲は aoto-core の決まりと同じ (突き合わせ: src/logic/rackPlaces.test.ts)。ラックの境を越える移動は、行き先のチェーンを名指ししないと
// 断られるので、名指ししない画面のドラッグとキーは、はじめから送らない。
import type { Device, DeviceId, Rack, RackChain, RackChainId, RackId } from "../types";
import type { ChainHost } from "./host";

export const racksOf = (host: Pick<ChainHost, "racks">): readonly Rack[] => host.racks ?? [];

export const membersOf = (rack: Rack): readonly DeviceId[] => rack.chains.flatMap(({ devices }) => devices);

/** デバイスの入っているラックとチェーン。ラックの外なら null。 */
export function homeOf(host: Pick<ChainHost, "racks">, device: DeviceId): { rack: Rack; chain: RackChain } | null {
  for (const rack of racksOf(host)) {
    const chain = rack.chains.find(({ devices }) => devices.includes(device));
    if (chain !== undefined) return { rack, chain };
  }
  return null;
}

/** ラック 1 つの行。 */
export interface RackLine {
  rack: Rack;
  /** ラックの番号 (1 始まり。CLI の `rack` と同じ)。 */
  number: number;
  /** 中のいちばん前のデバイス。ドラッグでは、ラックまるごとの前を指す。 */
  lead: DeviceId;
}
/** 欄の 1 行: ラックの外のデバイスか、ラック 1 つ。 */
export type Line = RackLine | { device: Device; rack: null };

export function linesOf(host: ChainHost): Line[] {
  const racks = racksOf(host).map((rack, at) => ({ rack, number: at + 1, members: membersOf(rack) }));
  return host.devices.flatMap((device): Line[] => {
    const own = racks.find(({ members }) => members.includes(device.id));
    if (own === undefined) return [{ device, rack: null }];
    return own.members[0] === device.id ? [{ rack: own.rack, number: own.number, lead: device.id }] : [];
  });
}

/** 行を指すデバイス: 外のデバイスか、ラックのいちばん前。 */
export const leadOf = (line: Line): DeviceId => (line.rack === null ? line.device.id : line.lead);

/** `device` が、行き先のチェーンを書かずに、`position` 番め (1 始まり。動かしたあとの番号) へ動けるか。音源を越えるかは見ない。 */
export function canSit(host: ChainHost, device: DeviceId, position: number): boolean {
  const home = homeOf(host, device);
  if (home !== null) {
    const first = host.devices.findIndex(({ id }) => home.chain.devices.includes(id)) + 1;
    return position >= first && position < first + home.chain.devices.length;
  }
  const others = host.devices.filter(({ id }) => id !== device);
  return racksOf(host).every((rack) => {
    const members = membersOf(rack);
    const before = others.findIndex(({ id }) => members.includes(id));
    return position - 1 <= before || position - 1 >= before + members.length;
  });
}

/** フォーカスを置くところ: デバイスの見出しか、チェーンの行。 */
export type Spot = { device: DeviceId } | { chain: RackChainId };

const beside = <T>(all: readonly T[], at: number): T | undefined => all[at + 1] ?? all[at - 1];

/** `id` を消したあと、フォーカスを移す先: 同じチェーンの隣 (うしろ、なければ前)、空になるならそのチェーンの行、ラックごと消えるなら隣の行。 */
export function spotBeside(host: ChainHost, id: DeviceId): Spot | null {
  const home = homeOf(host, id);
  if (home !== null && membersOf(home.rack).length > 1) {
    const next = beside(home.chain.devices, home.chain.devices.indexOf(id));
    return next === undefined ? { chain: home.chain.id } : { device: next };
  }
  return spotByLine(host, id);
}

/** いちばん前が `lead` の行がまるごと消えたあと、フォーカスを移す先: 隣の行。 */
export function spotByLine(host: ChainHost, lead: DeviceId): Spot | null {
  const lines = linesOf(host);
  const at = lines.findIndex((line) => leadOf(line) === lead);
  const line = at === -1 ? undefined : beside(lines, at);
  if (line === undefined) return null;
  if (line.rack === null) return { device: line.device.id };
  const [first] = line.rack.chains;
  return first === undefined ? null : { chain: first.id };
}

/** `device` を消すと、ラックごと消えるか (最後の 1 つか)。 */
export function takesRack(host: ChainHost, device: DeviceId): boolean {
  const home = homeOf(host, device);
  return home !== null && membersOf(home.rack).length === 1;
}

/** 選んでいないときに開いておくチェーン: つまみの開いているデバイスのもの。なければ、デバイスのある最初のもの。 */
export function openByRule({ chains }: Rack, opened?: DeviceId): RackChainId | null {
  const holding = chains.find(({ devices }) => opened !== undefined && devices.includes(opened));
  return (holding ?? chains.find(({ devices }) => devices.length > 0))?.id ?? null;
}

/** チェーンの音量。小数は、あるときだけ 1 桁。 */
export const gainText = (db: number): string => `${db.toFixed(1).replace(/\.0$/u, "").replace(/^-0$/u, "0")} dB`;

/** チェーンの行。 */
export interface ChainRow {
  chain: RackChain;
  /** チェーンの番号 (1 始まり。CLI の `chain` と同じ)。 */
  number: number;
  name: string;
  gain: string;
  /** 中のデバイスの数。なければ「空」。 */
  count: string;
  /** 読み上げの名前。 */
  label: string;
  /** 名前と、いまの状態。画面に出ているものを、すべて言う (説明として読み上げられる)。 */
  state: string;
}

/** `number` 番めのラックの、チェーンの行。 */
export const chainRows = (host: ChainHost, number: number, rack: Rack): ChainRow[] =>
  rack.chains.map((chain, at) => {
    const name = chain.name === "" ? "(名前なし)" : chain.name;
    const gain = gainText(chain.gain_db);
    const { length } = chain.devices;
    const devices = length === 0 ? "デバイスなし" : `デバイス ${length} 個`;
    return {
      chain,
      number: at + 1,
      name,
      gain,
      count: length === 0 ? "空" : String(length),
      label: `${host.name} ラック ${number} チェーン ${at + 1} ${name}`,
      state: [name, gain, ...(chain.muted ? ["ミュート中"] : []), devices].join("、"),
    };
  });

/** 空のチェーンが、何をするか。 */
export function emptyText({ bypassed = false }: Rack, { muted }: RackChain): string {
  if (muted) return "デバイスなし。ミュートを外すと、入った音がそのまま出る";
  return bypassed
    ? "デバイスなし。ラックのバイパスを外すと、入った音がそのまま出る"
    : "デバイスなし。入った音がそのまま出ている";
}

/** ラックの、読み上げの名前。もうなければ、番号は出ない。 */
export function rackName(host: ChainHost, rack: RackId): string {
  const at = racksOf(host).findIndex(({ id }) => id === rack);
  return at === -1 ? `${host.name} のラック` : `${host.name} ラック ${at + 1}`;
}

/** ラックのチェーン `lane` の行。もう無ければ undefined。 */
export const laneRow = (host: ChainHost, lane: RackChainId): ChainRow | undefined =>
  linesOf(host)
    .flatMap((line) => (line.rack === null ? [] : chainRows(host, line.number, line.rack)))
    .find(({ chain }) => chain.id === lane);
