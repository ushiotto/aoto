// プロジェクトの音声ファイルの一覧と、取り込む・探す・確かめる依頼。React にも Tauri にも依存しない。
import type { Asset, AssetState, AssetStatus, Request, View } from "../types";
import { believedOf, expecting } from "./request";
import { assetOf, formatText } from "./sampler";

export const importRequest = (seen: View, path: string): Request => ({
  op: "asset_import",
  path,
  ...expecting(believedOf(seen)),
});

/**
 * 音声ファイル `asset` を `path` から持ってくる。`replace` は、中身が違っても差し替える。押したときに見ていた `asset` と、
 * いま (`current`) 同じ ID が指すものの中身が違えば null: 選んでいるあいだに、文書かファイルが替わっている。
 */
export function locateRequest(asset: Asset, current: View, path: string, replace: boolean): Request | null {
  if (assetOf(current.project, asset.id)?.source.content.sha256 !== asset.source.content.sha256) return null;
  return {
    op: "asset_locate",
    asset: { id: asset.id },
    path,
    ...(replace ? { replace } : {}),
    ...expecting(believedOf(current)),
  };
}

/** 音声ファイルを、中身まで読んで確かめる。何も変えない。読めなかった音は、アプリが読み直す。 */
export const VERIFY: Request = { op: "asset_verify" };

/** 確かめた結果。どの中身について言っているかも持つ (差し替えたものには、当てない)。 */
export type Verified = ReadonlyMap<string, AssetStatus>;
export const NOT_VERIFIED: Verified = new Map();

const keyOf = (document: string, { id, source }: Asset) => `${document} ${id} ${source.content.sha256}`;

/** `asset_verify` の答えから、確かめた結果を取り出す。答えに無ければ null。 */
export function verifiedIn({ document, project, asset_report: report }: View): Verified | null {
  const states = report?.verified;
  if (states === undefined) return null;
  return new Map(
    (project.assets ?? []).flatMap((asset) => {
      const state = states.find((one) => one.asset === asset.id);
      return state === undefined ? [] : [[keyOf(document, asset), state.state] as const];
    }),
  );
}

/** `asset` の結果を忘れる (持ってきたので、もう当てはまらない)。 */
export const forgotten = (verified: Verified, document: string, asset: Asset): Verified =>
  new Map(Array.from(verified).filter(([key]) => key !== keyOf(document, asset)));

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

const fileOf = (view: View, asset: Asset): AssetState | undefined =>
  view.asset_files?.find((state) => state.asset === asset.id);

/** 音声ファイルの一覧。使えないものが先で、その中は番号の順。 */
export function assetRows(view: View, verified: Verified): AssetRow[] {
  const { assets = [], tracks } = view.project;
  const rows = assets.map((asset): AssetRow => {
    const now = fileOf(view, asset)?.state ?? "ok";
    const checked = verified.get(keyOf(view.document, asset));
    // いま見える状態は、あるかと長さだけ。中身は、確かめたときの結果で言う。
    const state = now === "ok" ? (checked ?? now) : now;
    const users = tracks.filter((track) =>
      track.devices.some((device) => device.kind === "instrument" && device.sample === asset.id),
    );
    const used = users.length === 0 ? "どのサンプラーも使っていない" : users.map(({ name }) => name).join("、");
    const sure = state === "ok" && checked === "ok" ? " (中身も確認済み)" : "";
    return {
      asset,
      detail: `${formatText(asset.source)} · ${used}`,
      state: `${STATES[state]}${sure}`,
      broken: state !== "ok",
    };
  });
  return [...rows.filter(({ broken }) => broken), ...rows.filter(({ broken }) => !broken)];
}

/** 下の帯のしるし (`使えない音声ファイル 2 件`)。すべて使えるなら null。 */
export function assetMark(view: View | null): string | null {
  const count = view?.asset_files?.filter(({ state }) => state !== "ok").length ?? 0;
  return count === 0 ? null : `使えない音声ファイル ${count} 件`;
}
