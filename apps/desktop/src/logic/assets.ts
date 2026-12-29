// プロジェクトの音声ファイルの一覧と、取り込む・探す・確かめる依頼。React にも Tauri にも依存しない。
import type { Asset, AssetId, AssetStatus, ImportTarget, SoundEntry, View } from "../types";
import { checkedFor, type Checked } from "./assetCheck";
import { isNoteClip } from "./clips";
import type { Aim } from "./premiseFiles";
import { believedOf, expecting, type DocumentRequest } from "./request";
import { formatText } from "./sampler";
import { lacksSongs } from "./songContent";
import type { SlotIds } from "./slots";

/** 音声ファイルの操作のうち、押したときに決まっているところ。 */
export type AssetAim = Extract<Aim, { op: "asset_import" | "asset_locate" | "asset_verify" }>;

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
/** 音声ファイルを、中身まで読んで確かめる。何も変えない。読めなかった音は、アプリが読み直す。 */
export const VERIFY: AssetAim = { op: "asset_verify" };
/** 音声ファイル `asset` を持ってくる。`replace` は、中身が違っても差し替える。 */
export const locating = (asset: Asset, replace: boolean): AssetAim => ({
  op: "asset_locate",
  asset: { id: asset.id },
  ...(replace ? { replace } : {}),
});

/** ファイルを選んでもらう操作か。 */
export const needsFile = (aim: AssetAim): boolean => aim.op !== "asset_verify";

/** `aim` を、`current` (送る直前に読んだ表示) を前提にした依頼にする。`path` は、選んだファイル (そのまま送る)。 */
export function assetRequest(aim: AssetAim, current: View, path: string): DocumentRequest {
  if (aim.op === "asset_verify") return aim;
  return { ...aim, path, ...expecting(believedOf(current)) };
}

const STATES: Readonly<Record<AssetStatus, string>> = {
  ok: "あり",
  missing: "見つからない",
  changed: "中身が違う",
  unreadable: "読めない",
};

/** 一覧の 1 行。 */
export interface AssetRow {
  asset: Asset;
  detail: string;
  state: string;
  /** 使えないか。 */
  broken: boolean;
}

/** ファイル 1 つの状態。`sure` は、中身まで確かめて、よかったか。 */
interface Condition {
  state: AssetStatus;
  sure: boolean;
}

/** 音声ファイルそれぞれの状態。一覧も、下の帯のしるしも、これだけを見る。 */
function conditionsOf(view: View, checked: Checked | null): ReadonlyMap<AssetId, Condition> {
  const states = checkedFor(checked, view)?.states;
  return new Map(
    (view.project.assets ?? []).map(({ id }) => {
      const now = view.asset_files?.find((file) => file.asset === id)?.state ?? "ok";
      const known = states?.get(id);
      // いま見える状態は、あるかと長さだけ。中身は、確かめたときの結果で言う。
      const state = now === "ok" ? (known ?? now) : now;
      return [id, { state, sure: state === "ok" && known === "ok" }];
    }),
  );
}

/** 音声ファイルの一覧。使えないものが先で、その中は番号の順。 */
export function assetRows(view: View, checked: Checked | null): AssetRow[] {
  const { assets = [], tracks } = view.project;
  const conditions = conditionsOf(view, checked);
  const rows = assets.map((asset): AssetRow => {
    const { state, sure } = conditions.get(asset.id) ?? { state: "ok", sure: false };
    const users = tracks.filter(
      (track) =>
        track.devices.some((device) => device.kind === "instrument" && device.sample === asset.id) ||
        [...track.clips, ...(track.song?.placements ?? []).map(({ clip }) => clip)].some(
          (clip) => clip !== null && !isNoteClip(clip) && clip.audio.asset === asset.id,
        ),
    );
    const unused = lacksSongs(view) ? "曲を読んでいます" : "どのサンプラーもクリップも使っていない";
    const used = users.length === 0 ? unused : users.map(({ name }) => name).join("、");
    return {
      asset,
      detail: `${formatText(asset.source)} · ${used}`,
      state: `${STATES[state]}${sure ? " (中身も確認済み)" : ""}`,
      broken: state !== "ok",
    };
  });
  return [...rows.filter(({ broken }) => broken), ...rows.filter(({ broken }) => !broken)];
}

/** 下の帯のしるし (`使えない音声ファイル 2 件`)。すべて使えるなら null。 */
export function assetMark(view: View | null, checked: Checked | null): string | null {
  if (view === null) return null;
  const count = Array.from(conditionsOf(view, checked).values()).filter(({ state }) => state !== "ok").length;
  return count === 0 ? null : `使えない音声ファイル ${count} 件`;
}
