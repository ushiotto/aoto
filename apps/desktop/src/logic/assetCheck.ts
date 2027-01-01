// 音声ファイルを中身まで確かめた結果 (`asset_verify`) を、どこまで信じてよいか。React にも Tauri にも依存しない。
//
// 結果は、確かめたときの文書・保存先・revision のものとして覚える。結果の知らせを取りこぼすと、別の文書を開いたあとで
// 尋ね直して受け取ることがあり、そのときの表示は、もう確かめた相手ではない (アプリが `result_of` で教える)。
// ファイルは、プロジェクトを変えずに直せる (同じ中身のファイルを戻した) ので、そのことが見えたら、結果を忘れる。
import type { AssetId, AssetStatus, Request, ResultOf, View } from "../types";
import { stateOf } from "./sampleState";
import { fileIn } from "./soundIndex";

/** 確かめた結果と、それが言っている文書・保存先・revision。 */
export interface Checked {
  of: ResultOf;
  states: ReadonlyMap<AssetId, AssetStatus>;
}

export const placeOf = ({ document, path, revision }: View): ResultOf => ({ document, path, revision });
export const isResultOf = (of: ResultOf, view: View): boolean =>
  of.document === view.document && of.path === view.path && of.revision === view.revision;

/** `view` にいま当てはまる結果。別の文書・保存先・revision のものなら null。 */
export const checkedFor = (checked: Checked | null, view: View): Checked | null =>
  checked !== null && isResultOf(checked.of, view) ? checked : null;

/** `asset_verify` の答えにある結果。答えに無ければ null。 */
export function resultIn(view: View): Checked | null {
  const states = view.asset_report?.verified;
  if (states === undefined) return null;
  return { of: view.result_of ?? placeOf(view), states: new Map(states.map(({ asset, state }) => [asset, state])) };
}

/** ディスクの上のファイルの、いま見える状態。 */
export const seenState = (view: View, id: AssetId) => fileIn(view.asset_files, id)?.state;
const isRead = (view: View, id: AssetId) => stateOf(view, id)?.state === "ready";

const without = (checked: Checked, gone: (id: AssetId, state: AssetStatus) => boolean): Checked => ({
  ...checked,
  states: new Map(Array.from(checked.states).filter(([id, state]) => !gone(id, state))),
});

/**
 * 表示が `before` から `after` に替わったあとも、まだ言える結果。ディスクの上の見え方が変わったファイル (戻した、消えた) と、
 * 使えないと言ったのに読み込めたファイルの結果は、忘れる。
 */
export function stillChecked(checked: Checked | null, before: View | null, after: View): Checked | null {
  const now = checkedFor(checked, after);
  if (now === null || before === null) return now;
  const moved = (id: AssetId) => {
    const was = seenState(before, id);
    return was !== undefined && was !== seenState(after, id);
  };
  const mended = (id: AssetId) => !isRead(before, id) && isRead(after, id);
  return without(now, (id, state) => moved(id) || (state !== "ok" && mended(id)));
}

/** ファイルを足す・戻す・動かす依頼。 */
const MENDING: ReadonlySet<Request["op"]> = new Set([
  "asset_import",
  "asset_locate",
  "asset_collect",
  "asset_restore",
  "asset_purge",
]);

/**
 * 通った依頼 `request` のあとにも言える結果。ファイルを足す・戻す・動かす依頼は、見え方の変わらない直し方 (長さの同じファイル)
 * かもしれないので、その相手 (分からなければ、すべて) の結果を忘れる。
 */
export function checkedAfter(checked: Checked | null, request: Request): Checked | null {
  if (checked === null || !MENDING.has(request.op)) return checked;
  const asset = request.op === "asset_locate" ? request.asset : null;
  return asset === null || typeof asset === "number" ? null : without(checked, (id) => id === asset.id);
}
