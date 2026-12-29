// デバイスとラックの並べ替えのドラッグ。DOM に依存しない。
import { CHAIN_PARTS } from "../parameters";
import type { Device, DeviceId, Rack, RackChainId, RackId } from "../types";
import type { Intent } from "./action";
import { isSource } from "./devices";
import type { ChainHost } from "./host";
import { crossRefusal, effectLines, placeDevice, placeRack, rackRefusal, type Place } from "./rackMoves";
import { homeOf, leadOf, linesOf, membersOf, racksOf } from "./racks";

/** ドラッグ中の並べ替え。離したときに 1 度だけ送る。 */
export interface ChainDrag {
  /** 動かしているデバイス。ラックなら、中のいちばん前のもの。 */
  device: DeviceId;
  /** まるごと動かしているラック。デバイス 1 つなら null。 */
  rack: RackId | null;
  /** 掴んだときの、ラックの形。 */
  shape: string;
  /** 掴んだときの並び。 */
  order: readonly DeviceId[];
  /** 入れるチェーン。いまいるものも入る。 */
  lanes: readonly RackChainId[];
  /** ラックの外で入れる場所: 同じ部分 (音源の前か、うしろ) に並ぶもの。ラックは、中のいちばん前のデバイスで指す。外へ出せないなら null。 */
  room: readonly DeviceId[] | null;
  /** その部分のすぐうしろにあるデバイス (ノートのデバイスなら、音源)。なければ null。 */
  end: DeviceId | null;
  /** 離したら入るところ。まだ動かしていないか、入れられないところの上なら null。 */
  to: Place | null;
}

/** 並んでいるデバイス 1 つの、画面での縦の範囲。 */
interface Box {
  device: DeviceId;
  top: number;
  bottom: number;
}
/** チェーン 1 本の範囲。 */
export interface LaneBox {
  chain: RackChainId;
  top: number;
  /** 行 (名前と音量) の下の端。 */
  row: number;
  bottom: number;
  /** 見えているデバイス。たたんであれば、空。 */
  devices: readonly Box[];
}
/** ラックの外の 1 行。ラックなら、中のチェーンも。 */
export interface LineBox extends Box {
  lanes: readonly LaneBox[];
}

const idsOf = (devices: readonly Device[]) => devices.map((device) => device.id);

/** どのラックのどのチェーンに、どのデバイスがいるか。名前・音量・ミュートは、並べ替えに関わらない。 */
const shapeOf = (host: ChainHost): string =>
  JSON.stringify(racksOf(host).map(({ id, chains }) => [id, chains.map((chain) => [chain.id, chain.devices])]));

/** ラックを掴む。ほかのラックの中へは入らないので、行き先はどれも、ラックの外の行の前か、いちばんうしろ。 */
function liftRack(rack: Rack, host: ChainHost): ChainDrag | null {
  const lead = host.devices.find(({ id }) => membersOf(rack).includes(id));
  const drag = lead === undefined ? null : lift(lead, host);
  const lines = effectLines(host);
  return drag && { ...drag, rack: rack.id, lanes: [], room: lines.map((line) => leadOf(line)) };
}

/** デバイスかラックを掴む。音源は動かせないので null。 */
export function lift(held: Device | Rack, host: ChainHost): ChainDrag | null {
  if ("chains" in held) return liftRack(held, host);
  const device = held;
  if (isSource(device)) return null;
  const part = idsOf(host.devices.filter((other) => CHAIN_PARTS[other.kind] === CHAIN_PARTS[device.kind]));
  const home = homeOf(host, device.id);
  const order = idsOf(host.devices);
  const open = racksOf(host).filter((rack) => crossRefusal(host, device, rack) === null);
  const outside = linesOf(host).map((line) => leadOf(line));
  return {
    device: device.id,
    rack: null,
    shape: shapeOf(host),
    order,
    lanes: open.flatMap(({ chains }) => chains.map(({ id }) => id)),
    room: home !== null && crossRefusal(host, device, null) !== null ? null : outside.filter((id) => part.includes(id)),
    end: order[order.indexOf(part.at(-1) ?? device.id) + 1] ?? null,
    to: null,
  };
}

const above = (y: number) => (box: Box) => y < (box.top + box.bottom) / 2;

/** ポインターが、`lines` のどのチェーンの上にあるか。 */
const laneAt = (y: number, lines: readonly LineBox[]): LaneBox | undefined =>
  lines.flatMap(({ lanes }) => lanes).find((lane) => y >= lane.top && y < lane.bottom);

/**
 * ポインターの高さから、入る場所を決める。チェーンの行の上なら、そのいちばんうしろ (たたんであっても、開かない)。ほかは、中央がポインターより
 * 下にある、最初のデバイスの前。入れられないチェーンの上では、どこにも入らない。ノートのデバイスは、音源を越えない。ラックを
 * 動かしているあいだは、ほかのラックも 1 つの行で、その中央より上か下か。
 */
export function hover(drag: ChainDrag, y: number, lines: readonly LineBox[]): ChainDrag {
  const lane = drag.rack === null && drag.end === null ? laneAt(y, lines) : undefined;
  if (lane !== undefined) {
    if (!drag.lanes.includes(lane.chain)) return { ...drag, to: null };
    const below = y < lane.row ? undefined : lane.devices.find(above(y));
    return { ...drag, to: { lane: lane.chain, before: below?.device ?? null } };
  }
  const { room } = drag;
  if (room === null) return { ...drag, to: null };
  const below = lines.filter(({ device }) => room.includes(device)).find(above(y));
  return { ...drag, to: { lane: null, before: below?.device ?? drag.end } };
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

/** 離したときに送る操作。動かしていなければ・入れられないところなら、null。 */
export const drop = ({ device, rack, to }: ChainDrag): Intent | null =>
  to && (rack === null ? placeDevice(device, to) : placeRack(rack, to.before));

/** 運んでいるものが、`one` (デバイス 1 つか、ラックまるごと) か。ラックを運んでいるとき、中のデバイスは、どれも運んでいない。 */
export const carries = (drag: ChainDrag | null, one: Device | Rack): boolean =>
  "chains" in one ? drag?.rack === one.id : drag?.rack === null && drag.device === one.id;

/** ドラッグのあいだ、`rack` の見出しに出す、入れられない・外へ出せないわけ。ラックを運んでいるなら、どのラックも的ではないので、null。 */
export const refusedBy = (host: ChainHost, drag: ChainDrag | null, rack: Rack): string | null =>
  drag?.rack === null ? rackRefusal(host, drag.device, rack) : null;

/** 離すと、`lane` (null なら、ラックの外) の `before` の前 (null なら、いちばんうしろ) に入るか。 */
export const landsAt = (drag: ChainDrag | null, lane: RackChainId | null, before: DeviceId | null): boolean =>
  drag?.to?.lane === lane && drag.to.before === before;
