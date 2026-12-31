import { useCallback, useEffect, useSyncExternalStore } from "react";
import { read } from "../api";
import { createOutlineStore } from "../logic/outlineStore";
import { createPartStore, finestOf, type PartStore, type PartWish } from "../logic/partStore";
import type { OutlineOf } from "../logic/sampleState";
import { partOf, type WaveWindow } from "../logic/waveWindow";
import type { OutlinePart, SampleOutline, TableOutline } from "../types";

export { outlineOf, tableOutlineOf } from "../logic/sampleState";

/** 画面全体で 1 つの、波形の絵の置き場。どのスロットも、どの波形の欄も、ここから受け取る。 */
const STORE = createOutlineStore(async (asset) => {
  const reading = await read({ op: "sample_outline", asset: { id: asset } });
  return reading?.sample_outline ?? null;
});

/** ウェーブテーブルの表にした音声ファイルの、並んだ波形の絵の置き場。 */
const TABLES = createOutlineStore(async (asset) => {
  const reading = await read({ op: "table_outline", asset: { id: asset } });
  return reading?.table_outline ?? null;
});

/** 音声ファイルの、範囲を決めた絵を尋ねる。 */
const askPart = async ({ asset, part }: PartWish) => {
  const reading = await read({ op: "sample_outline", asset: { id: asset }, part });
  return reading?.sample_outline ?? null;
};
/** 拡大した波形の、見ている範囲の絵の置き場。 */
const PARTS = createPartStore(askPart);
/** ループの範囲を頼んだ答えの置き場。使うのは、端のすぐ手前の打音だけ。 */
const LOOPS = createPartStore(askPart);

/** 置き場 `store` に、音のこの範囲を欲しいと言う。null なら、言わない。 */
function useWanted(store: PartStore, { asset, sha256, ready }: OutlineOf, part: OutlinePart | null) {
  const [start, end, points] = [part?.start, part?.end, part?.points];
  useEffect(
    () =>
      ready && start !== undefined && end !== undefined && points !== undefined
        ? store.want({ sha256, asset, part: { start, end, points } })
        : undefined,
    [store, ready, asset, sha256, start, end, points],
  );
}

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

/** 表の、並んだ波形の絵。まだ無い・表を選んでいないあいだは null。決まりは {@link useOutline} と同じ。 */
export function useTableOutline(of: OutlineOf | null): TableOutline | null {
  const [asset, sha256, ready] = [of?.asset, of?.sha256 ?? "", of?.ready === true];
  useEffect(() => (ready && asset !== undefined ? TABLES.want({ sha256, asset }) : undefined), [ready, asset, sha256]);
  const subscribe = useCallback((changed: () => void) => TABLES.subscribe(sha256, changed), [sha256]);
  const outline = useSyncExternalStore(subscribe, () => TABLES.outline(sha256));
  return ready ? outline : null;
}

/** 見ている範囲の、細かい絵。全体を見ているか、まだ無ければ null: 届くまでは、全体の絵を伸ばして描く。 */
export function useOutlinePart({ asset, sha256, ready }: OutlineOf, seen: WaveWindow): SampleOutline | null {
  const part = partOf(seen);
  useWanted(PARTS, { asset, sha256, ready }, part);
  const parts = useSyncExternalStore(PARTS.subscribe, () => PARTS.parts(sha256));
  return ready && part !== null ? finestOf(parts, seen) : null;
}

/** 音の、ループの範囲を頼んだ答えのうち、いま持っているもの。 */
export const useLoopEnds = ({ sha256 }: OutlineOf): readonly SampleOutline[] =>
  useSyncExternalStore(LOOPS.subscribe, () => LOOPS.parts(sha256));
/** 音の、ループの範囲を尋ねる。答えは {@link useLoopEnds} に届く。 */
export const useLoopWanted = (of: OutlineOf, loop: OutlinePart | null): void => {
  useWanted(LOOPS, of, loop);
};
