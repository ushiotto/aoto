// ラックの境を越える移動と、チェーンに足すこと。DOM に依存しない。
//
// 行き先と位置は、モデル (crates/aoto-core/src/racks.rs) が受け付けるものと同じ (突き合わせ: src/logic/rackPlaces.test.ts)。
import { CHAIN_PARTS } from "../parameters";
import type { Device, DeviceId, DeviceKind, Project, Rack, RackChainId, RackId } from "../types";
import type { Explained, Intent } from "./action";
import { findDevice, moveDevice } from "./devices";
import { findHost, hostsOf, pointAt, type ChainHost } from "./host";
import { homeOf, leadOf, linesOf, membersOf, racksOf, type Line } from "./racks";
import type { Direction } from "./trackCommands";

/** ラックと、そのあるチェーン。もう無ければ null。 */
function findRack(project: Project, id: RackId): { host: ChainHost; rack: Rack } | null {
  for (const host of hostsOf(project)) {
    const rack = racksOf(host).find((one) => one.id === id);
    if (rack !== undefined) return { host, rack };
  }
  return null;
}

/** デバイスの置き場所。 */
export interface Place {
  /** ラックのチェーン。ラックの外なら null。 */
  lane: RackChainId | null;
  /** このデバイスの前 (ラックなら、中のいちばん前のもので指す)。null なら、いちばんうしろ。 */
  before: DeviceId | null;
}

const laneOf = (host: ChainHost, device: DeviceId): RackChainId | null => homeOf(host, device)?.chain.id ?? null;
const rackWith = (host: ChainHost, lane: RackChainId): Rack | undefined =>
  racksOf(host).find(({ chains }) => chains.some(({ id }) => id === lane));

/** `device` を、いまのチェーンから `rack` (null なら、ラックの外) へ移せないわけ。移せるなら null。 */
export function crossRefusal(host: ChainHost, device: Device, rack: Rack | null): string | null {
  if (CHAIN_PARTS[device.kind] !== "audio") return "ラックに入れられるのは、エフェクトだけです";
  const home = homeOf(host, device.id)?.rack;
  if (home !== undefined && home.id !== rack?.id && membersOf(home).length === 1)
    return "ラックの最後の 1 つは、外へ出せません";
  return rack !== null && device.kind === "compressor" && typeof device.key === "number"
    ? "Key のあるコンプレッサーは、入れられません"
    : null;
}

/** ドラッグのあいだ、`rack` に出すわけ: そこへ入れられないか、そこから出せない。どちらでもなければ null。 */
export function rackRefusal(host: ChainHost, id: DeviceId, rack: Rack): string | null {
  const device = host.devices.find((one) => one.id === id);
  if (device === undefined) return null;
  return crossRefusal(host, device, homeOf(host, id)?.rack.id === rack.id ? null : rack);
}

/** チェーン `lane` の中で、`before` の前 (null なら、いちばんうしろ) が、`device` を除いた並びの何番め (0 始まり) か。無ければ null。 */
function indexInside(host: ChainHost, lane: RackChainId, before: DeviceId | null, device?: DeviceId): number | null {
  const others = host.devices.map(({ id }) => id).filter((id) => id !== device);
  const chains = rackWith(host, lane)?.chains ?? [];
  const lanes = chains.map(({ id, devices }) => ({ id, devices: devices.filter((one) => one !== device) }));
  const at = lanes.findIndex(({ id }) => id === lane);
  const own = lanes[at];
  if (own === undefined) return null;
  if (before !== null) return own.devices.includes(before) ? others.indexOf(before) : null;
  const [first] = lanes.flatMap(({ devices }) => devices);
  // 空になったラックは、デバイスのいた場所から始まる。
  const begins = first === undefined ? host.devices.findIndex(({ id }) => id === device) : others.indexOf(first);
  return begins + lanes.slice(0, at + 1).flatMap(({ devices }) => devices).length;
}

/** ラックの外の、`before` の前が、`device` を除いた並びの何番め (0 始まり) か。無ければ null。 */
function indexOutside(host: ChainHost, before: DeviceId | null, device: DeviceId): number | null {
  const others = host.devices.map(({ id }) => id).filter((id) => id !== device);
  if (before === null) return others.length;
  const rack = homeOf(host, before)?.rack;
  const at = others.findIndex((id) => (rack === undefined ? id === before : membersOf(rack).includes(id)));
  return at === -1 ? null : at;
}

/** いまのチェーンの中で動かす。行き先のチェーンは書かない。 */
function moveWithin(host: ChainHost, device: DeviceId, before: DeviceId | null): Intent {
  const last = homeOf(host, device)?.chain.devices.at(-1);
  if (before !== null || last === undefined) return moveDevice(device, before);
  return moveDevice(device, host.devices[host.devices.findIndex(({ id }) => id === last) + 1]?.id ?? null);
}

/** デバイスを `place` へ動かす。もう無いところ・移せないところ・いまと同じところなら、何も送らない。 */
export const placeDevice =
  (id: DeviceId, { lane, before }: Place): Intent =>
  (project) => {
    const found = findDevice(project, id);
    if (found === null) return null;
    const { host, device } = found;
    if (laneOf(host, id) === lane) return moveWithin(host, id, before)(project);
    const rack = lane === null ? null : rackWith(host, lane);
    if (rack === undefined || crossRefusal(host, device, rack) !== null) return null;
    const at = lane === null ? indexOutside(host, before, id) : indexInside(host, lane, before, id);
    if (at === null) return null;
    return {
      type: "device_move",
      track: pointAt(host.id),
      device: { id },
      position: at + 1,
      chain: rack === null || lane === null ? "none" : { rack: { id: rack.id }, chain: { id: lane } },
    };
  };

/** 上から読む順で、境を 1 つ越えた先。越える境が無ければ null。 */
function acrossBorder(host: ChainHost, id: DeviceId, direction: Direction): Place | null {
  const home = homeOf(host, id);
  const lines = linesOf(host);
  const own = lines.findIndex((line) => (line.rack === null ? line.device.id === id : line.rack === home?.rack));
  if (home === null) {
    const ahead = direction === 1 ? lines.slice(own + 1) : lines.slice(0, own).toReversed();
    const rack = ahead.find((line) => line.rack !== null)?.rack;
    const lane = rack?.chains.at(direction === 1 ? 0 : -1);
    return lane === undefined ? null : { lane: lane.id, before: null };
  }
  const next = home.rack.chains.indexOf(home.chain) + direction;
  const lane = next < 0 ? undefined : home.rack.chains[next];
  if (lane !== undefined) return { lane: lane.id, before: null };
  const beside = lines[direction === 1 ? own + 1 : own];
  return { lane: null, before: beside === undefined ? null : leadOf(beside) };
}

/** デバイスに、ラックの境を 1 つ越えさせる: 外、チェーン 1 のうしろ、チェーン 2 のうしろ、…、ラックのうしろ。越えられなければ、わけを言う。 */
export function crossDevice(id: DeviceId, direction: Direction): Explained {
  const aim = (project: Project) => {
    const found = findDevice(project, id);
    const place = found && acrossBorder(found.host, id, direction);
    return place && { ...found, place };
  };
  return {
    explained: (project) => {
      const place = aim(project)?.place;
      return place === undefined ? null : placeDevice(id, place)(project);
    },
    refusal: (project) => {
      const aimed = aim(project);
      if (aimed === null) return null;
      const { host, device, place } = aimed;
      return crossRefusal(host, device, place.lane === null ? null : (rackWith(host, place.lane) ?? null));
    },
  };
}

/** 音源のうしろの行: エフェクトと、ラック。ラックの動ける範囲。 */
export const effectLines = (host: ChainHost): Line[] =>
  linesOf(host).filter((line) => line.rack !== null || CHAIN_PARTS[line.device.kind] === "audio");

/** ラックを、中のデバイスごと、ラックの外の `before` の前 (null なら、いちばんうしろ) へ動かす。もう無ければ・いまと同じところなら、何も送らない。 */
export const placeRack =
  (id: RackId, before: DeviceId | null): Intent =>
  (project) => {
    const found = findRack(project, id);
    if (found === null) return null;
    const { host, rack } = found;
    const members = membersOf(rack);
    const others = host.devices.map((device) => device.id).filter((device) => !members.includes(device));
    const at = before === null ? others.length : others.indexOf(before);
    const now = host.devices.findIndex((device) => members.includes(device.id));
    return at === -1 || at === now
      ? null
      : { type: "rack_move", track: pointAt(host.id), rack: { id }, position: at + 1 };
  };

/** ラックを、1 つ前 (-1)・1 つうしろ (1) の行と入れ替える。ほかのラックは 1 つのものとして飛び越え、音源は越えない。 */
export const shiftRack =
  (id: RackId, direction: Direction): Intent =>
  (project) => {
    const found = findRack(project, id);
    if (found === null) return null;
    const lines = effectLines(found.host);
    const own = lines.findIndex((line) => line.rack === found.rack);
    const passed = own + direction < 0 ? undefined : lines[own + direction];
    if (passed === undefined) return null;
    const next = direction === -1 ? passed : lines[own + 2];
    return placeRack(id, next === undefined ? null : leadOf(next))(project);
  };

/** エフェクトを、チェーン `lane` のいちばんうしろに足す。 */
export const insertInto =
  (on: Pick<ChainHost, "id">, lane: RackChainId, kind: DeviceKind): Intent =>
  (project) => {
    const host = findHost(project, on.id);
    const rack = host && rackWith(host, lane);
    const at = host && indexInside(host, lane, null);
    if (host === undefined || rack === undefined || at === null || at === undefined) return null;
    return {
      type: "device_insert",
      track: pointAt(host.id),
      position: at + 1,
      kind,
      chain: { rack: { id: rack.id }, chain: { id: lane } },
    };
  };
