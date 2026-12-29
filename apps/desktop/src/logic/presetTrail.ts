// プリセットを当てる先を追う: 当てるたびに新しい ID になるデバイスの行き先と、チェーンがほかで変わっていないか。
import type { Device, DeviceId, DocumentId, Rack, RackChainId, RackId, View } from "../types";
import { findHost, type ChainHost } from "./host";
import { racksOf } from "./racks";
import type { HostId } from "./slots";

/** ラックのチェーン 1 本。 */
export interface Lane {
  rack: RackId;
  chain: RackChainId;
}

/** プリセットを当てる先・保存するもの: チェーン 1 本か、その中のデバイス 1 つか、デバイスを足すラックのチェーン。 */
export interface PresetAim {
  host: HostId;
  /** 欄を開いたときのデバイス。当てるたびに新しい ID のデバイスに替わるので、いまのものは {@link deviceNow} で探す。 */
  device: DeviceId | null;
  /** 当てると、ここのいちばんうしろに足す。何も入れ替えないので、`device` は null。 */
  into?: Lane;
}

/** 当てて入れ替わったデバイスの、前の ID から次の ID へ。 */
export type Heirs = ReadonlyMap<DeviceId, DeviceId>;

/**
 * `device` か、それと入れ替わったデバイスのうち、いまチェーンにあるもの。無ければ null。Undo で前のものに戻っても、続けて
 * 別のプリセットを試せる。
 */
export function deviceNow({ devices }: Pick<ChainHost, "devices">, device: DeviceId, heirs: Heirs): DeviceId | null {
  const passed = new Set<DeviceId>();
  for (let at: DeviceId | undefined = device; at !== undefined && !passed.has(at); at = heirs.get(at)) {
    passed.add(at);
    const id = at;
    if (devices.some((own) => own.id === id)) return id;
  }
  return null;
}

/** `before` の `device` を入れ替えたあとの `after` で、同じところにあるデバイス。ほかも変わっていたら、分からない (null)。 */
function heirOf(before: ChainHost, after: ChainHost, device: DeviceId): DeviceId | null {
  const index = before.devices.findIndex((own) => own.id === device);
  const same =
    index !== -1 &&
    before.devices.length === after.devices.length &&
    before.devices.every((own, at) => at === index || own.id === after.devices[at]?.id);
  return same ? (after.devices[index]?.id ?? null) : null;
}

/** `aim` に当てたあと (送る直前 `now` から、終わったあと `view`) の、入れ替わったデバイスの行き先。 */
export function passedOn(heirs: Heirs, { host, device }: PresetAim, { now, view }: { now: View; view: View }): Heirs {
  const [before, after] = [findHost(now.project, host), findHost(view.project, host)];
  if (device === null || before === undefined || after === undefined) return heirs;
  const from = deviceNow(before, device, heirs);
  const to = from === null ? null : heirOf(before, after, from);
  return from === null || to === null || from === to ? heirs : new Map([...heirs, [from, to]]);
}

/** チェーンの中身。空のチェーンとラックの混ぜ方は、デバイスの並びには出ない。 */
interface Contents {
  devices: readonly Device[];
  racks: readonly Rack[];
}

/** 自分が当てて、チェーン `host` が `from` から `to` に替わったこと。 */
export interface Passage {
  host: HostId;
  from: Contents;
  to: Contents;
}

function chainIn({ project }: View, host: HostId): Contents {
  const own = findHost(project, host);
  return own === undefined ? { devices: [], racks: [] } : { devices: own.devices, racks: racksOf(own) };
}

/** `host` に当てたときの、替わりかた (送る直前 `now` から、終わったあと `view`)。 */
export const passageOf = ({ host }: PresetAim, { now, view }: { now: View; view: View }): Passage => ({
  host,
  from: chainIn(now, host),
  to: chainIn(view, host),
});

const written = (contents: Contents | readonly Device[]): string => JSON.stringify(contents);

/**
 * 当てる・保存するものを `aim` としたとき、同じと言うために見るもの: チェーンごとなら、ラックも含めた中身のすべて。デバイス 1 つなら、
 * 並び (ID) と、そのデバイスの中身。足すだけなら、何も見ない: 足す先のチェーンがまだあることは、依頼を作るとき (src/logic/presets.ts)
 * に確かめる。
 */
const watched = (contents: Contents, { device, into }: PresetAim, heirs: Heirs): string => {
  if (into !== undefined) return "";
  if (device === null) return written(contents);
  const { devices } = contents;
  const id = deviceNow({ devices }, device, heirs);
  return written(devices.filter((own) => own.id === id)) + devices.map((own) => own.id).join(",");
};

const CHANGED = "見ていたチェーンが、ほかで変わりました。何もしていません。いまの中身を見て、もう 1 度押してください";

/**
 * 押したとき (`seen`) に見ていたチェーンが、送る直前 (`now`) までに、ほかで変わっていれば、その理由。押したあとに自分が当てて
 * 替わった分 (`own`、古い順) は、続けて押した人が当てにしているとおりなので、変わったことにしない。
 */
export function chainChanged(
  aim: PresetAim,
  { seen, now }: { seen: View; now: View },
  own: readonly Passage[],
  heirs: Heirs,
): string | null {
  const believed = own.reduce(
    (chain, { host, from, to }) => (host === aim.host && written(chain) === written(from) ? to : chain),
    chainIn(seen, aim.host),
  );
  return watched(believed, aim, heirs) === watched(chainIn(now, aim.host), aim, heirs) ? null : CHANGED;
}

/** 行き先と、それがどの文書のことか。ID は文書ごとのもので、別の文書では、同じ番号が無関係なデバイスを指す。 */
export interface Trail {
  document: DocumentId | null;
  heirs: Heirs;
}

const NO_HEIRS: Heirs = new Map();
export const NO_TRAIL: Trail = { document: null, heirs: NO_HEIRS };

/** `document` のデバイスの行き先。ほかの文書のことしか知らなければ、何も知らない。 */
export const heirsIn = (trail: Trail, document: DocumentId | null): Heirs =>
  trail.document === document ? trail.heirs : NO_HEIRS;

/** `aim` に当てたあとの行き先。当てているあいだに文書が替わっていたら、比べるものがないので、変えない。 */
export function followed(trail: Trail, aim: PresetAim, { now, view }: { now: View; view: View }): Trail {
  const { document } = now;
  if (view.document !== document) return trail;
  return { document, heirs: passedOn(heirsIn(trail, document), aim, { now, view }) };
}
