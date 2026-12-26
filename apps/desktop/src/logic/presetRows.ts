// プリセットの一覧の行。React にも Tauri にも依存しない。
//
// 当たるかどうかは、アプリの答え (`misfits`・`state`) をそのまま使う。画面は、チェーンの決まりを持たない。
import { CHAIN_PARTS } from "../parameters";
import type { Device, DeviceId, PresetEntry, PresetReport } from "../types";
import { KIND_NAMES, nameOf } from "./devices";
import type { ChainHost } from "./host";
import type { PresetAim } from "./presets";

/** aoto に入っているプリセットの名前の頭。 */
const FACTORY = "factory:";
export const isFactory = (name: string): boolean => name.startsWith(FACTORY);

/** 画面に出す名前。 */
export const labelOf = (name: string): string => (isFactory(name) ? name.slice(FACTORY.length) : name);

/** 当てる先の種類: チェーンの持ち主の種類と、入れ替えるデバイスの部分 (チェーンごとなら null)。 */
export interface Place {
  host: ChainHost["role"];
  part: (typeof CHAIN_PARTS)[keyof typeof CHAIN_PARTS] | null;
}

export function placeOf(host: ChainHost, device: DeviceId | null): Place {
  const own = host.devices.find(({ id }) => id === device);
  return { host: host.role, part: own === undefined ? null : CHAIN_PARTS[own.kind] };
}

/** 当てる先の名前。入れ替わっている途中のデバイスは、まだ名前がない。 */
export function titleOf(host: ChainHost, { device: asked }: PresetAim, device: Device | undefined): string {
  if (asked === null) return `${host.name} のチェーン全体`;
  return device === undefined ? `${host.name} のデバイス` : nameOf(host, device);
}

/** `entry` を `place` に当てられない理由。当てられるなら null。 */
function whyNotAt({ state, problem = "", misfits = [] }: PresetEntry, { host, part }: Place): string | null {
  switch (state) {
    case "newer":
      return `aoto を更新すると使えます: ${problem}`;
    case "unreadable":
      return `読めないので、触りません: ${problem}`;
    case "sound_missing":
      return `音がライブラリにないので、当てられません: ${problem}`;
    case "ready": {
      const misfit =
        misfits.find(({ hosts }) => hosts.includes(host)) ??
        (part === null ? undefined : misfits.find(({ parts }) => parts.includes(part)));
      return misfit?.reason ?? null;
    }
    default:
      return state satisfies never;
  }
}

/** 一覧の 1 行。 */
export interface PresetRow {
  /** 依頼に書く名前。 */
  name: string;
  label: string;
  /** aoto に入っているものか (偽なら、利用者のもの)。 */
  factory: boolean;
  /** 何が入っているか。 */
  detail: string;
  /** 当てられない理由。当てられるなら null。 */
  why: string | null;
  /** 名前を変える・消すことができるか。 */
  editable: boolean;
  /** 行の高さ (px)。styles.css の `.preset-row` と同じ。 */
  height: number;
}

/** 行の高さ (px)。当てられない行は、理由のぶんだけ高い。 */
const HEIGHTS = { fits: 38, refused: 82 } as const;

/** 何が入っているか。読めないものは、分からない。 */
export function contentsOf({ chain, devices, sound }: PresetEntry): string {
  if (devices.length === 0) return chain ? "チェーン · デバイスなし" : "";
  const names = devices.map((kind) => KIND_NAMES[kind]).join(", ");
  return [chain ? "チェーン" : "デバイス", names, ...(sound === undefined ? [] : [sound])].join(" · ");
}

/** 中身を読めたか。読めないものは、名前も変えず、置き換えも消しもしない。 */
export const readable = ({ state }: PresetEntry): boolean => state === "ready" || state === "sound_missing";

function rowOf(entry: PresetEntry, place: Place): PresetRow {
  const { name } = entry;
  const why = whyNotAt(entry, place);
  const factory = isFactory(name);
  return {
    name,
    label: labelOf(name),
    factory,
    detail: contentsOf(entry),
    why,
    editable: !factory && readable(entry),
    height: why === null ? HEIGHTS.fits : HEIGHTS.refused,
  };
}

const folded = (text: string): string => text.normalize("NFC").toLowerCase();

/** 名前に `typed` を含むものの行。当てられるものが先で、その中の順は、アプリの並べた順。 */
export function presetRows(entries: readonly PresetEntry[], typed: string, place: Place): PresetRow[] {
  const wanted = folded(typed.trim());
  const rows = entries.filter(({ name }) => folded(labelOf(name)).includes(wanted)).map((entry) => rowOf(entry, place));
  return [...rows.filter(({ why }) => why === null), ...rows.filter(({ why }) => why !== null)];
}

/** 並べなかった数の言葉。無ければ null。 */
export const omittedText = ({ omitted = 0 }: PresetReport): string | null =>
  omitted === 0 ? null : `多すぎるので、ほかの ${omitted} 件は出ていません`;
