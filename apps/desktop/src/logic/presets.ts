// プリセットの依頼。当てる先を追うのは presetTrail.ts、一覧の行は presetRows.ts、尋ねることと結果の言葉は presetSteps.ts。
import type { DeviceId, PresetSeen, RackId, Request, View } from "../types";
import { findHost, pointAt } from "./host";
import { deviceNow, rackNow, type Heirs, type PresetAim } from "./presetTrail";
import { laneRow, racksOf } from "./racks";
import { believedOf, expecting, type DocumentRequest, type OutsideRequest } from "./request";

export const PRESET_LIST: OutsideRequest = { op: "preset_list" };

const GONE = "当てる先のデバイスが、もうありません。何もしていません";
const NO_RACK = "当てる先のラックが、もうありません。何もしていません";
const NO_LANE = "足す先のチェーンが、もうありません。何もしていません";

/** 送る直前の状態での、当てる先。無ければ、その理由。 */
function aimed(
  { host, device, rack }: PresetAim,
  now: View,
  heirs: Heirs,
): { track: ReturnType<typeof pointAt>; id?: DeviceId; rack?: RackId } | string {
  const there = findHost(now.project, host);
  if (there === undefined) return GONE;
  if (rack !== undefined) {
    const own = rackNow(racksOf(there), rack, heirs);
    return own === null ? NO_RACK : { track: pointAt(host), rack: own };
  }
  if (device === null) return { track: pointAt(host) };
  const id = deviceNow(there, device, heirs);
  return id === null ? GONE : { track: pointAt(host), id };
}

/**
 * `name` を当てる依頼。デバイスかラックが先なら、それと入れ替える。足すだけなら、そのいちばんうしろに。
 * ラックの外に足すとき (`end`) も、行き先 (`none`) を書く: チェーンごとのプリセットは、行き先のある依頼では断られるので、チェーンを消さない。
 */
export function loadRequest(name: string, aim: PresetAim, now: View, heirs: Heirs): DocumentRequest | string {
  const at = aimed(aim, now, heirs);
  if (typeof at === "string") return at;
  const { into } = aim;
  if (into === "end") return { op: "preset_load", name, track: at.track, chain: "none", ...expecting(believedOf(now)) };
  if (into !== undefined) {
    const there = findHost(now.project, aim.host);
    if (there === undefined || laneRow(there, into.chain) === undefined) return NO_LANE;
    const chain = { rack: { id: into.rack }, chain: { id: into.chain } };
    return { op: "preset_load", name, track: at.track, chain, ...expecting(believedOf(now)) };
  }
  const replaces = {
    ...(at.id === undefined ? {} : { replaces: { id: at.id } }),
    ...(at.rack === undefined ? {} : { replaces_rack: { id: at.rack } }),
  };
  return { op: "preset_load", name, track: at.track, ...replaces, ...expecting(believedOf(now)) };
}

/**
 * 一覧で見た、自分のプリセット。消す・名前を変える・置き換えるのは、これでしか頼めない: 名前だけでは、別のライブラリの同じ名前のものや、
 * 見たあとで替わったものにも届く。`seen` は、アプリが並べたときのしるしで、アプリが、書く直前にいまのものと比べる。
 */
export interface SeenPreset {
  name: string;
  seen: PresetSeen;
}

/** 保存する名前と、置き換えると確かめたもののしるし。しるしがなければ、同じ名前のものがあるとき、アプリが断る。 */
export type SaveAs = Pick<SeenPreset, "name"> & Partial<Pick<SeenPreset, "seen">>;

/** いまの設定を保存する依頼。 */
export function saveRequest({ name, seen }: SaveAs, aim: PresetAim, now: View, heirs: Heirs): DocumentRequest | string {
  const at = aimed(aim, now, heirs);
  if (typeof at === "string") return at;
  const part = {
    ...(at.id === undefined ? {} : { device: { id: at.id } }),
    ...(at.rack === undefined ? {} : { rack: { id: at.rack } }),
  };
  const replace = seen === undefined ? {} : { overwrite: seen };
  return { op: "preset_save", name, track: at.track, ...part, ...replace, ...expecting(believedOf(now)) };
}

export const renameRequest = ({ name, seen }: SeenPreset, to: string, now: View): DocumentRequest => ({
  op: "preset_rename",
  from: name,
  seen,
  to,
  ...expecting(believedOf(now)),
});

export const deleteRequest = ({ name, seen }: SeenPreset, now: View): DocumentRequest => ({
  op: "preset_delete",
  name,
  seen,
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
