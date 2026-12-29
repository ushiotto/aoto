// プリセットの一覧の行。React にも Tauri にも依存しない。
//
// 当たるかどうかは、アプリの答え (`misfits`・`state`) をそのまま使う。画面は、チェーンの決まりを持たない。
import { CHAIN_PARTS } from "../parameters";
import type { Device, PresetEntry, PresetReport } from "../types";
import { KIND_NAMES, nameOf } from "./devices";
import type { ChainHost } from "./host";
import { isFactory, labelOf, shownName } from "./presetName";
import type { PresetAim } from "./presetTrail";
import { laneRow } from "./racks";

/** 当てる先の種類: チェーンの持ち主の種類と、入れ替えるデバイスの部分 (チェーンごとなら null)。 */
export interface Place {
  host: ChainHost["role"];
  part: (typeof CHAIN_PARTS)[keyof typeof CHAIN_PARTS] | null;
}

export function placeOf(host: ChainHost, { device, into }: Omit<PresetAim, "host">): Place {
  // ラックのチェーンに入るのは、エフェクトと入れ替えられるものだけ (突き合わせ: crates/aoto-app/tests/presets.rs)。
  if (into !== undefined) return { host: host.role, part: "audio" };
  const own = host.devices.find(({ id }) => id === device);
  return { host: host.role, part: own === undefined ? null : CHAIN_PARTS[own.kind] };
}

/** 当てる先の名前。入れ替わっている途中のデバイスは、まだ名前がない。 */
export function titleOf(host: ChainHost, { device: asked, into }: PresetAim, device: Device | undefined): string {
  if (into !== undefined) return `${laneRow(host, into.chain)?.label ?? host.name} に足す`;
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
    case "sound_damaged":
      return `音のファイルが壊れているので、当てられません: ${problem}`;
    case "sound_unreadable":
      return `音のファイルを調べられないので、当てられません: ${problem}`;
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
  /** 画面に出す・読み上げる名前。 */
  label: string;
  /** aoto に入っているものか (偽なら、利用者のもの)。 */
  factory: boolean;
  /** 何が入っているか。 */
  detail: string;
  /** 当てられない理由。当てられるなら null。 */
  why: string | null;
  /** 名前を変える・消すことができるか (アプリが、しるしを付けて並べたか)。 */
  editable: boolean;
  /** 行の高さ (px)。styles.css の `.preset-row` と同じ。 */
  height: number;
}

/** 行の高さ (px)。当てられない行は、理由のぶんだけ高い。 */
const HEIGHTS = { fits: 38, refused: 82 } as const;

/** 何のプリセットかの、画面での名前。 */
const HOLDS: Record<NonNullable<PresetEntry["kind"]>, string> = {
  device: "デバイス",
  chain: "チェーン",
  rack: "ラック",
};

/** 何が入っているか。読めないものは、分からない。ラックの数を言うのは、チェーンのプリセットだけ。 */
export function contentsOf({ kind: holds, devices, racks, sound }: PresetEntry): string {
  if (devices.length === 0) return holds === "chain" ? "チェーン · デバイスなし" : "";
  const names = devices.map((kind) => KIND_NAMES[kind]).join(", ");
  const count = holds === "chain" && racks !== undefined ? `ラック ${racks}` : "";
  const parts = [holds === undefined ? "" : HOLDS[holds], count, names, sound ?? ""];
  return parts.filter((part) => part !== "").join(" · ");
}

function rowOf(entry: PresetEntry, place: Place): PresetRow {
  const { name } = entry;
  const why = whyNotAt(entry, place);
  const factory = isFactory(name);
  return {
    name,
    label: shownName(name),
    factory,
    detail: contentsOf(entry),
    why,
    editable: entry.seen !== undefined,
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
