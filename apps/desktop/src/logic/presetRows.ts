// プリセットの一覧の行。React にも Tauri にも依存しない。
//
// 当たるかどうかは、アプリの答え (`misfits`・`state`) をそのまま使う。画面は、チェーンの決まりを持たない。
import { CHAIN_PARTS } from "../parameters";
import type { Device, PresetEntry, PresetMisfit, PresetReport } from "../types";
import { KIND_NAMES, nameOf } from "./devices";
import type { ChainHost } from "./host";
import { isFactory, labelOf, shownName } from "./presetName";
import type { PresetAim } from "./presetTrail";
import { laneRow, rackName } from "./racks";

/** 当てる先の種類: チェーンの持ち主の種類と、入れ替えるデバイスの部分。ラックなら `rack`、末尾に足すなら `end`、チェーンごとなら null。 */
export interface Place {
  host: ChainHost["role"];
  part: (typeof CHAIN_PARTS)[keyof typeof CHAIN_PARTS] | "rack" | "end" | null;
}

export function placeOf(host: ChainHost, { device, rack, into }: Omit<PresetAim, "host">): Place {
  if (rack !== undefined) return { host: host.role, part: "rack" };
  if (into === "end") return { host: host.role, part: "end" };
  // ラックのチェーンに入るのは、エフェクトと入れ替えられるものだけ (突き合わせ: crates/aoto-app/tests/presets.rs)。
  if (into !== undefined) return { host: host.role, part: "audio" };
  const own = host.devices.find(({ id }) => id === device);
  return { host: host.role, part: own === undefined ? null : CHAIN_PARTS[own.kind] };
}

/** 当てる先の名前。入れ替わっている途中のデバイスは、まだ名前がない。 */
export function titleOf(host: ChainHost, { device: asked, rack, into }: PresetAim, device: Device | undefined): string {
  if (rack !== undefined) return rackName(host, rack);
  if (into === "end") return `${host.name} の末尾に足す`;
  if (into !== undefined) return `${laneRow(host, into.chain)?.label ?? host.name} に足す`;
  if (asked === null) return `${host.name} のチェーン全体`;
  return device === undefined ? `${host.name} のデバイス` : nameOf(host, device);
}

/**
 * 当たるチェーンでも、`part` には当てられない理由。足すだけのとき (`end`) に当たるのは、ラックと、ノートかエフェクトのデバイスの 1 つ: 音源と
 * チェーンごとのものは、どちらとも入れ替えられない (突き合わせ: crates/aoto-app/tests/preset_one_rack.rs)。
 */
function misfitIn({ kind, misfits = [] }: PresetEntry, part: Place["part"]): PresetMisfit | undefined {
  if (part === null) return undefined;
  if (part === "rack") return misfits.find(({ rack }) => rack === true);
  const to = (own: "notes" | "audio") => misfits.find(({ parts }) => parts.includes(own));
  if (part !== "end") return misfits.find(({ parts }) => parts.includes(part));
  return kind === "rack" || to("notes") === undefined ? undefined : to("audio");
}

/** どこに当てても使えない理由。使えるものなら null。 */
function brokenBy({ state, problem = "" }: PresetEntry): string | null {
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
    case "ready":
      return null;
    default:
      return state satisfies never;
  }
}

/** デバイス 1 つのプリセットの、部分ごとの呼び名。 */
const PART_WORDS = { notes: "ノートのデバイス", instrument: "音源", audio: "エフェクト" } as const;

/** 欄のチェーンに、そもそも居場所のないものの呼び名。理由は 4 つ: 音源がある・ない、ノートのデバイス、LFO。 */
function strangerWords({ kind, devices }: PresetEntry, host: Place["host"]): string {
  if (devices.includes("instrument")) return "音源のあるプリセット";
  if (kind === "chain" && host === "track") return "音源のないチェーンのプリセット";
  return devices.some((own) => CHAIN_PARTS[own] === "notes") ? "ノートのデバイスのプリセット" : "LFO のあるプリセット";
}

/**
 * `place` には当てられないものの呼び名。当てられるなら null。当てられるかはアプリの答えで決め、呼び名は、種類と場所から選ぶ: アプリの文は CLI の
 * ためのもので、画面で打たないオプションを言う。
 */
function misplacedAs(entry: PresetEntry, { host, part }: Place): string | null {
  const { kind, devices, misfits = [] } = entry;
  if (misfits.some(({ hosts }) => hosts.includes(host))) return strangerWords(entry, host);
  if (misfitIn(entry, part) === undefined) return null;
  if (kind === "chain") return "チェーン全体のプリセット";
  if (kind === "rack") return "ラックのプリセット";
  const [own] = devices;
  return own === undefined || part === "rack"
    ? "デバイス 1 つのプリセット"
    : `${PART_WORDS[CHAIN_PARTS[own]]}のプリセット`;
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
  /** 当てられるか、ここでは使えないか、どこでも使えないか。 */
  use: "fits" | "misplaced" | "broken";
  /** 当てられない理由。ここでは使えないものなら、まとまりの呼び名。当てられるなら空。 */
  why: string;
  /** 名前を変える・消すことができるか (アプリが、しるしを付けて並べたか)。 */
  editable: boolean;
  /** 行の高さ (px)。src/styles/library.css の `.preset-row` と同じ。 */
  height: number;
}

/** 当てられないもののまとまりの、見出し。 */
export interface PresetHeading {
  heading: string;
  /** 高さ (px)。src/styles/library.css の `.preset-heading` と同じ。 */
  height: number;
}

/** 高さ (px)。ここでは使えないものは 1 行。どこでも使えないものは、1 つずつ違う理由のぶんだけ高い。 */
const HEIGHTS = { heading: 24, fits: 38, misplaced: 24, broken: 82 } as const;

/** 何のプリセットかの、画面での名前。 */
const HOLDS: Record<NonNullable<PresetEntry["kind"]>, string> = {
  device: "デバイス",
  chain: "チェーン",
  rack: "ラック",
};

/** 何が入っているか。読めないものは、分からない。ラックの数を言うのは、チェーンのプリセットだけ。数は、長い行で切れないように、先に言う。 */
export function contentsOf({ kind: holds, devices, racks, pads, sound }: PresetEntry): string {
  if (devices.length === 0) return holds === "chain" ? "チェーン · デバイスなし" : "";
  const names = devices.map((kind) => KIND_NAMES[kind]).join(", ");
  const count = holds === "chain" && racks !== undefined ? `ラック ${racks}` : "";
  const kit = pads === undefined ? "" : `パッド ${pads}`;
  const parts = [holds === undefined ? "" : HOLDS[holds], count, kit, names, sound ?? ""];
  return parts.filter((part) => part !== "").join(" · ");
}

function rowOf(entry: PresetEntry, place: Place): PresetRow {
  const { name } = entry;
  const broken = brokenBy(entry);
  const misplaced = broken === null ? misplacedAs(entry, place) : null;
  const unused = misplaced === null ? "fits" : "misplaced";
  const use = broken === null ? unused : "broken";
  const factory = isFactory(name);
  return {
    name,
    label: shownName(name),
    factory,
    detail: contentsOf(entry),
    use,
    why: broken ?? misplaced ?? "",
    editable: entry.seen !== undefined,
    height: HEIGHTS[use],
  };
}

const folded = (text: string): string => text.normalize("NFC").toLowerCase();

const under = (heading: string, rows: readonly PresetRow[]): (PresetHeading | PresetRow)[] =>
  rows.length === 0 ? [] : [{ heading, height: HEIGHTS.heading }, ...rows];

/**
 * 名前に `typed` を含むものの行。当てられるものが先。ここでは使えないものは、うしろに、わけごとに見出し 1 つでまとめ、どこでも使えないものが
 * 最後。どのまとまりの中も、アプリの並べた順。
 */
export function presetRows(
  entries: readonly PresetEntry[],
  typed: string,
  place: Place,
): (PresetHeading | PresetRow)[] {
  const wanted = folded(typed.trim());
  const rows = entries.filter(({ name }) => folded(labelOf(name)).includes(wanted)).map((entry) => rowOf(entry, place));
  const misplaced = rows.filter(({ use }) => use === "misplaced");
  const reasons = [...new Set(misplaced.map(({ why }) => why))];
  return [
    ...rows.filter(({ use }) => use === "fits"),
    ...reasons.flatMap((why) =>
      under(
        `ここでは使えない: ${why}`,
        misplaced.filter((row) => row.why === why),
      ),
    ),
    ...under(
      "どこでも使えない",
      rows.filter(({ use }) => use === "broken"),
    ),
  ];
}

/** 並べなかった数の言葉。無ければ null。 */
export const omittedText = ({ omitted = 0 }: PresetReport): string | null =>
  omitted === 0 ? null : `多すぎるので、ほかの ${omitted} 件は出ていません`;
