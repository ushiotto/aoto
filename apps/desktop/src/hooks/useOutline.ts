import { useEffect, useSyncExternalStore } from "react";
import { execute } from "../api";
import { createOutlineStore } from "../logic/outlineStore";
import { stateOf } from "../logic/sampleState";
import type { Asset, AssetId, SampleOutline, View } from "../types";

/** 画面全体で 1 つの、波形の絵の置き場。どのスロットも、どの波形の欄も、ここから受け取る。 */
const STORE = createOutlineStore(async (asset) => {
  const outcome = await execute({ op: "sample_outline", asset: { id: asset } });
  return outcome.ok ? (outcome.view.sample_outline ?? null) : null;
});

/** 絵を描く音。スロットの絵を、変わったときだけ描き直せるように、値だけで持つ。 */
export interface OutlineOf {
  asset: AssetId;
  /** 中身の指紋。 */
  sha256: string;
  /** 読み込みが済んでいるか。済むまで、アプリは絵を持っていない。 */
  ready: boolean;
}

export const outlineOf = (view: View, asset: Asset): OutlineOf => ({
  asset: asset.id,
  sha256: asset.source.content.sha256,
  ready: stateOf(view, asset.id)?.state === "ready",
});

/**
 * 音の波形の絵。まだ無い・読み込みが済んでいないあいだは null: 前の中身の絵を、新しい音のものとして見せない。断られたら
 * (読み込みが取り消された)、次に `ready` になったときに尋ね直す。
 */
export function useOutline({ asset, sha256, ready }: OutlineOf): SampleOutline | null {
  useEffect(() => (ready ? STORE.want({ sha256, asset }) : undefined), [ready, asset, sha256]);
  const outline = useSyncExternalStore(STORE.subscribe, () => STORE.outline(sha256));
  return ready ? outline : null;
}
