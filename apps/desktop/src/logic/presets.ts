// プリセットの当てる先と、依頼。一覧の行は presetRows.ts、尋ねることと結果の言葉は presetSteps.ts。
import type { Device, DeviceId, Request, View } from "../types";
import { findHost, pointAt, type ChainHost } from "./host";
import { believedOf, expecting, type DocumentRequest, type OutsideRequest } from "./request";
import type { HostId } from "./slots";

export const PRESET_LIST: OutsideRequest = { op: "preset_list" };

/** プリセットを当てる先・保存するもの: チェーン 1 本か、その中のデバイス 1 つ。 */
export interface PresetAim {
  host: HostId;
  /** 欄を開いたときのデバイス。当てるたびに新しい ID のデバイスに替わるので、いまのものは {@link deviceNow} で探す。 */
  device: DeviceId | null;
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

/** 自分が当てて、チェーン `host` が `from` から `to` に替わったこと。 */
export interface Passage {
  host: HostId;
  from: readonly Device[];
  to: readonly Device[];
}

const chainIn = ({ project }: View, host: HostId): readonly Device[] => findHost(project, host)?.devices ?? [];

/** `host` に当てたときの、替わりかた (送る直前 `now` から、終わったあと `view`)。 */
export const passageOf = ({ host }: PresetAim, { now, view }: { now: View; view: View }): Passage => ({
  host,
  from: chainIn(now, host),
  to: chainIn(view, host),
});

const written = (devices: readonly Device[]): string => JSON.stringify(devices);

/** 当てる・保存するものを `aim` としたとき、同じと言うために見るもの: 並び (ID) と、入れ替える・保存するデバイスの中身。 */
const watched = (devices: readonly Device[], { device }: PresetAim, heirs: Heirs): string => {
  if (device === null) return written(devices);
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

const GONE = "当てる先のデバイスが、もうありません。何もしていません";

/** 送る直前の状態での、当てる先。無ければ、その理由。 */
function aimed(
  { host, device }: PresetAim,
  now: View,
  heirs: Heirs,
): { track: ReturnType<typeof pointAt>; id?: DeviceId } | string {
  const there = findHost(now.project, host);
  if (there === undefined) return GONE;
  if (device === null) return { track: pointAt(host) };
  const id = deviceNow(there, device, heirs);
  return id === null ? GONE : { track: pointAt(host), id };
}

/** `name` を当てる依頼。デバイスが先なら、それと入れ替える。 */
export function loadRequest(name: string, aim: PresetAim, now: View, heirs: Heirs): DocumentRequest | string {
  const at = aimed(aim, now, heirs);
  if (typeof at === "string") return at;
  const replaces = at.id === undefined ? {} : { replaces: { id: at.id } };
  return { op: "preset_load", name, track: at.track, ...replaces, ...expecting(believedOf(now)) };
}

/** いまの設定を `name` として保存する依頼。`overwrite` は、置き換えると確かめたあとだけ。 */
export function saveRequest(
  name: string,
  overwrite: boolean,
  aim: PresetAim,
  now: View,
  heirs: Heirs,
): DocumentRequest | string {
  const at = aimed(aim, now, heirs);
  if (typeof at === "string") return at;
  const device = at.id === undefined ? {} : { device: { id: at.id } };
  const replace = overwrite ? { overwrite } : {};
  return { op: "preset_save", name, track: at.track, ...device, ...replace, ...expecting(believedOf(now)) };
}

export const renameRequest = (from: string, to: string, now: View): DocumentRequest => ({
  op: "preset_rename",
  from,
  to,
  ...expecting(believedOf(now)),
});

export const deleteRequest = (name: string, now: View): DocumentRequest => ({
  op: "preset_delete",
  name,
  ...expecting(believedOf(now)),
});

/** ライブラリのフォルダを選ぶ依頼。null なら、既定に戻す。 */
export const folderRequest = (folder: string | null, now: View): DocumentRequest => ({
  op: "library_set",
  folder,
  ...expecting(believedOf(now)),
});

/** 画面の外から来た依頼 `request` のあとの状態。ライブラリを変えたかもしれないなら、数を進める (開いている一覧を読み直すしるし)。 */
export const shelvedBy = <S extends { shelved: number }>(state: S, { op }: Request): S =>
  op === "preset_save" || op === "preset_rename" || op === "preset_delete" || op === "library_set"
    ? { ...state, shelved: state.shelved + 1 }
    : state;
