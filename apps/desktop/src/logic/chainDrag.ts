// デバイスの並べ替えのドラッグ。DOM に依存しない。
import { CHAIN_PARTS } from "../parameters";
import type { Device, DeviceId, RackChainId } from "../types";
import type { Intent } from "./action";
import { isSource, moveDevice } from "./devices";
import type { ChainHost } from "./host";
import { homeOf, leadOf, linesOf, racksOf } from "./racks";

/** ドラッグ中の並べ替え。離したときに 1 度だけ送る。 */
export interface ChainDrag {
  /** 動かしているデバイス。 */
  device: DeviceId;
  /** 入っているラックのチェーン。その中だけで動く。ラックの外なら null で、ラックは 1 つのものとして飛び越える。 */
  home: RackChainId | null;
  /** 掴んだときの、ラックの形。 */
  shape: string;
  /** 掴んだときの並び。 */
  order: readonly DeviceId[];
  /** 入れる場所: 掴んだデバイスと同じチェーンか、同じ部分 (音源の前か、うしろ) に並ぶもの。ラックは、中のいちばん前のデバイスで指す。 */
  room: readonly DeviceId[];
  /** そのすぐうしろにあるデバイス (ノートのデバイスなら、音源)。なければ null。 */
  end: DeviceId | null;
  /** 離したら、このデバイスの前に入る (null なら、いちばんうしろ)。まだ動かしていなければ undefined。 */
  before: DeviceId | null | undefined;
}

/** 並んでいるデバイス 1 つの、画面での縦の範囲。 */
export interface Box {
  device: DeviceId;
  top: number;
  bottom: number;
}

const idsOf = (devices: readonly Device[]) => devices.map((device) => device.id);

/** どのラックのどのチェーンに、どのデバイスがいるか。名前・音量・ミュートは、並べ替えに関わらない。 */
const shapeOf = (host: ChainHost): string =>
  JSON.stringify(racksOf(host).map(({ id, chains }) => [id, chains.map((chain) => [chain.id, chain.devices])]));

/** デバイスを掴む。音源は動かせないので null。 */
export function lift(device: Device, host: ChainHost): ChainDrag | null {
  if (isSource(device)) return null;
  const { devices } = host;
  const part = idsOf(devices.filter((other) => CHAIN_PARTS[other.kind] === CHAIN_PARTS[device.kind]));
  const own = homeOf(host, device.id)?.chain;
  const order = idsOf(devices);
  return {
    device: device.id,
    home: own?.id ?? null,
    shape: shapeOf(host),
    order,
    room:
      own?.devices ??
      linesOf(host)
        .map((line) => leadOf(line))
        .filter((id) => part.includes(id)),
    end: order[order.indexOf((own?.devices ?? part).at(-1) ?? device.id) + 1] ?? null,
    before: undefined,
  };
}

/** ポインターの高さから、入る場所を決める: 中央がポインターより下にある、最初のデバイスの前。音源は越えない。 */
export function hover(drag: ChainDrag, y: number, boxes: readonly Box[]): ChainDrag {
  const below = boxes.find((box) => drag.room.includes(box.device) && y < (box.top + box.bottom) / 2);
  return { ...drag, before: below?.device ?? drag.end };
}

/**
 * まだ続けられるか。掴んだあとで並びかラックが変わったら (CLI が足した・消した・動かした、Undo された)、null:
 * 見ていた並びで決めた行き先を、見ていない並びに当てない。
 */
export function liveChainDrag(drag: ChainDrag | null, host: ChainHost): ChainDrag | null {
  if (drag === null || drag.shape !== shapeOf(host)) return null;
  const now = idsOf(host.devices);
  return now.length === drag.order.length && now.every((id, at) => id === drag.order[at]) ? drag : null;
}

/** 離したときに送る操作。動かしていなければ・自分の前に入れるなら、null。 */
export const drop = (drag: ChainDrag): Intent | null =>
  drag.before === undefined || drag.before === drag.device ? null : moveDevice(drag.device, drag.before);

/** 離すと、いちばん前が `lead` のラックの、どこに入るか: ラックの前か、中のチェーンのいちばんうしろか。どちらでもなければ null。 */
export function dropIn(drag: ChainDrag | null, lead: DeviceId): "before" | RackChainId | null {
  if (drag === null) return null;
  if (drag.home === null) return drag.before === lead ? "before" : null;
  return drag.before === drag.end ? drag.home : null;
}
