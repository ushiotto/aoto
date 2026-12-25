// デバイスの並べ替えのドラッグ。DOM に依存しない。
import type { Device, DeviceId } from "../types";
import type { Intent } from "./action";
import { isSource, moveDevice } from "./devices";

/** ドラッグ中の並べ替え。離したときに 1 度だけ送る。 */
export interface ChainDrag {
  /** 動かしているデバイス。 */
  device: DeviceId;
  /** 掴んだときの並び。 */
  order: readonly DeviceId[];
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

/** デバイスを掴む。音源は動かせないので null。 */
export function lift(device: Device, devices: readonly Device[]): ChainDrag | null {
  return isSource(device) ? null : { device: device.id, order: idsOf(devices), before: undefined };
}

/** ポインターの高さから、入る場所を決める: 中央がポインターより下にある、最初のデバイスの前。音源の前には入らない。 */
export function hover(drag: ChainDrag, y: number, boxes: readonly Box[]): ChainDrag {
  const [, ...effects] = boxes;
  const below = effects.find((box) => y < (box.top + box.bottom) / 2);
  return { ...drag, before: below?.device ?? null };
}

/**
 * まだ続けられるか。掴んだあとで並びが変わったら (CLI が足した・消した・動かした、Undo された)、null:
 * 見ていた並びで決めた行き先を、見ていない並びに当てない。
 */
export function liveChainDrag(drag: ChainDrag | null, devices: readonly Device[]): ChainDrag | null {
  if (drag === null) return null;
  const now = idsOf(devices);
  return now.length === drag.order.length && now.every((id, at) => id === drag.order[at]) ? drag : null;
}

/** 離したときに送る操作。動かしていなければ・自分の前に入れるなら、null。 */
export const drop = (drag: ChainDrag): Intent | null =>
  drag.before === undefined || drag.before === drag.device ? null : moveDevice(drag.device, drag.before);
