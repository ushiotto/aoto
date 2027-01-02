// プロジェクトの音声ファイルの一覧と、取り込む・探す・確かめる依頼。React にも Tauri にも依存しない。
import type { Asset, AssetId, AssetStatus, ImportTarget, SoundEntry, Spread, Track, View } from "../types";
import type { ScreenCommand } from "./action";
import { checkedFor, seenState, type Checked } from "./assetCheck";
import { usersOf } from "./assetUse";
import type { Aim } from "./premiseFiles";
import { plain } from "./plainText";
import { believedOf, expecting, type DocumentRequest } from "./request";
import { assetOf, formatText } from "./sampler";
import { lacksLists } from "./toldLists";
import type { SlotIds } from "./slots";

/** 音声ファイルの操作のうち、押したときに決まっているところ。 */
export type AssetAim = Extract<
  Aim,
  {
    op:
      | "asset_import"
      | "assets_import"
      | "asset_locate"
      | "asset_verify"
      | "asset_unused"
      | "asset_purge"
      | "asset_restore"
      | "asset_collect";
  }
>;

/**
 * 取り込む。`slot` があれば、その空のスロットに置く: アプリの依頼 1 つ、Undo の 1 段で、参照だけ・クリップだけが残ることはない。
 */
export const importing = (slot?: SlotIds): AssetAim => ({
  op: "asset_import",
  ...(slot === undefined ? {} : { into: { type: "slot", ...slot } }),
});
/** 見つけた音 `sound` を、`into` へ取り込む (無ければ、取り込むだけ)。見ていた中身でなければ、アプリが断る。 */
export const importingFound = ({ seen }: Pick<SoundEntry, "seen">, into?: ImportTarget): AssetAim => ({
  op: "asset_import",
  seen,
  ...(into === undefined ? {} : { into }),
});
/** 人が選んだファイルを取り込み、`into` に置く。 */
export const importingInto = (into?: ImportTarget): AssetAim => ({
  op: "asset_import",
  ...(into === undefined ? {} : { into }),
});
/** 人が選んだいくつものファイルを、この順に取り込み、`into` に置く。1 つの編集で、Undo の 1 段。 */
export const importingSeveral = (files: readonly string[], into?: Spread): AssetAim => ({
  op: "assets_import",
  order: { files: [...files], ...(into === undefined ? {} : { into }) },
});
/** 音声ファイルを、中身まで読んで確かめる。何も変えない。読めなかった音は、アプリが読み直す。 */
export const VERIFY: AssetAim = { op: "asset_verify" };
/** 音声ファイル `asset` を持ってくる。`replace` は、中身が違っても差し替える。 */
export const locating = (asset: Asset, replace: boolean): AssetAim => ({
  op: "asset_locate",
  asset: { id: asset.id },
  ...(replace ? { replace } : {}),
});

/** 使われていないファイルを、中身まで読んで調べる。何も変えない。 */
export const UNUSED: AssetAim = { op: "asset_unused" };
/** 使われていないファイルを隔離する。30 日のあいだ、戻せる。 */
export const PURGE: AssetAim = { op: "asset_purge" };
/** 隔離のフォルダ `folder` のものを、もとの場所に戻す。 */
export const restoring = (folder: string): AssetAim => ({ op: "asset_restore", folder });
/** 足りないファイルを、フォルダ `folder` から写す。 */
export const collecting = (folder: string): AssetAim => ({ op: "asset_collect", folder });

/** ファイルを選んでもらう操作か。 */
export const needsFile = (aim: AssetAim): boolean => aim.op === "asset_import" || aim.op === "asset_locate";

/** `aim` を、`current` (送る直前に読んだ表示) を前提にした依頼にする。`path` は、選んだファイル (そのまま送る)。 */
export function assetRequest(aim: AssetAim, current: View, path: string): DocumentRequest {
  if (aim.op === "asset_verify" || aim.op === "asset_unused") return aim;
  const believed = expecting(believedOf(current));
  return aim.op === "asset_import" || aim.op === "asset_locate"
    ? { ...aim, path, ...believed }
    : { ...aim, ...believed };
}

const STATES: Readonly<Record<Seen, string>> = {
  looking: "調べています",
  ok: "あり",
  missing: "見つからない",
  changed: "中身が違う",
  unreadable: "読めない",
};

/** まだ見ていないことも、状態の 1 つ: 「あり」とは言わない。 */
type Seen = AssetStatus | "looking";

/** 一覧の 1 行。 */
export interface AssetRow {
  asset: Asset;
  detail: string;
  state: string;
  /** 使えないか。 */
  broken: boolean;
  /** 一覧から外せないわけ。外せるなら null。 */
  whyKept: string | null;
}

const isBroken = (state: Seen): boolean => state !== "ok" && state !== "looking";

/** ファイル 1 つの状態。`sure` は、中身まで確かめて、よかったか。 */
interface Condition {
  state: Seen;
  sure: boolean;
}

/** 音声ファイルそれぞれの状態。一覧も、下の帯のしるしも、これだけを見る。 */
function conditionsOf(view: View, checked: Checked | null): ReadonlyMap<AssetId, Condition> {
  const states = checkedFor(checked, view)?.states;
  return new Map(
    (view.project.assets ?? []).map(({ id }) => {
      const now = seenState(view, id) ?? "looking";
      const known = states?.get(id);
      // いま見える状態は、あるかと長さだけ。中身は、確かめたときの結果で言う。
      const state = now === "ok" ? (known ?? now) : now;
      return [id, { state, sure: state === "ok" && known === "ok" }];
    }),
  );
}

/** 一覧から外せないわけ。外せるなら null。 */
function whyKept(view: View, users: readonly Track[]): string | null {
  if (lacksLists(view.project)) return "曲を読み終わるまで、使われているかが分かりません";
  return users.length === 0
    ? null
    : `${users.map(({ name }) => plain(name)).join("、")} が使っています。先に、そこから外してください`;
}

/** アセットのフォルダの中のファイル `file` を、人の読む名前で。曲のものでなければ、そのまま。 */
export function fileTitle({ asset_files: files, project }: View, file: string): string {
  const id = files?.find((own) => own.file === file)?.asset;
  return assetOf(project, id ?? null)?.source.name ?? file;
}

/** 音声ファイル `asset` を、一覧から外す。ファイルは消えない。 */
export const removeAsset = ({ id }: Pick<Asset, "id">): ScreenCommand => ({ type: "asset_remove", asset: { id } });

/** 音声ファイルの一覧。使えないものが先で、その中は番号の順。 */
export function assetRows(view: View, checked: Checked | null): AssetRow[] {
  const { assets = [] } = view.project;
  const conditions = conditionsOf(view, checked);
  const rows = assets.map((asset): AssetRow => {
    const { state, sure } = conditions.get(asset.id) ?? { state: "looking", sure: false };
    const users = usersOf(view.project, asset.id);
    const unused = lacksLists(view.project) ? "曲を読んでいます" : "どのサンプラーも、パッドも、クリップも使っていない";
    const used = users.length === 0 ? unused : users.map(({ name }) => name).join("、");
    return {
      asset,
      detail: `${formatText(asset.source)} · ${used}`,
      state: `${STATES[state]}${sure ? " (中身も確認済み)" : ""}`,
      broken: isBroken(state),
      whyKept: whyKept(view, users),
    };
  });
  return [...rows.filter(({ broken }) => broken), ...rows.filter(({ broken }) => !broken)];
}

/** 下の帯のしるし (`使えない音声ファイル 2 件`)。音声ファイルのあるドライブが答えなければ、そう言う。言うことがなければ null。 */
export function assetMark(view: View | null, checked: Checked | null): string | null {
  if (view === null) return null;
  const count = Array.from(conditionsOf(view, checked).values()).filter(({ state }) => isBroken(state)).length;
  const broken = count === 0 ? [] : [`使えない音声ファイル ${count} 件`];
  const waiting = view.looking === undefined ? [] : ["音声ファイルのドライブの答えを待っています"];
  return [...broken, ...waiting].join("・") || null;
}
