import { useCallback, useEffect, useSyncExternalStore } from "react";
import { read } from "../api";
import { createOutlineStore } from "../logic/outlineStore";
import { createPartStore, finestOf } from "../logic/partStore";
import type { OutlineOf } from "../logic/sampleState";
import { partOf, type WaveWindow } from "../logic/waveWindow";
import type { SampleOutline } from "../types";

export { outlineOf } from "../logic/sampleState";

/** 画面全体で 1 つの、波形の絵の置き場。どのスロットも、どの波形の欄も、ここから受け取る。 */
const STORE = createOutlineStore(async (asset) => {
  const reading = await read({ op: "sample_outline", asset: { id: asset } });
  return reading?.sample_outline ?? null;
});

/** 拡大した波形の、見ている範囲の絵の置き場。 */
const PARTS = createPartStore(async ({ asset, part }) => {
  const reading = await read({ op: "sample_outline", asset: { id: asset }, part });
  return reading?.sample_outline ?? null;
});

/**
 * 音の波形の絵。まだ無い・読み込みが済んでいないあいだは null: 前の中身の絵を、新しい音のものとして見せない。断られたら
 * (読み込みが取り消された)、次に `ready` になったときに尋ね直す。
 */
export function useOutline({ asset, sha256, ready }: OutlineOf): SampleOutline | null {
  useEffect(() => (ready ? STORE.want({ sha256, asset }) : undefined), [ready, asset, sha256]);
  const subscribe = useCallback((changed: () => void) => STORE.subscribe(sha256, changed), [sha256]);
  const outline = useSyncExternalStore(subscribe, () => STORE.outline(sha256));
  return ready ? outline : null;
}

/** 見ている範囲の、細かい絵。全体を見ているか、まだ無ければ null: 届くまでは、全体の絵を伸ばして描く。 */
export function useOutlinePart({ asset, sha256, ready }: OutlineOf, seen: WaveWindow): SampleOutline | null {
  const part = partOf(seen);
  const [start, end, points] = [part?.start, part?.end, part?.points];
  useEffect(
    () =>
      ready && start !== undefined && end !== undefined && points !== undefined
        ? PARTS.want({ sha256, asset, part: { start, end, points } })
        : undefined,
    [ready, asset, sha256, start, end, points],
  );
  const parts = useSyncExternalStore(PARTS.subscribe, () => PARTS.parts(sha256));
  return ready && part !== null ? finestOf(parts, seen) : null;
}
