// 音声ファイルと、その状態を、ID で引く。スロット 512 個が、それぞれ頭から探すと、音の多い曲では表示 1 つに何万回も比べるので、
// 索引を作るのは並び 1 つにつき 1 度だけ。DOM に依存しない。
import type { Asset, AssetId, AssetState, SampleState } from "../types";

/**
 * 並びの中を、`keyOf` の値で引くもの。索引は、並びそのもの (同じオブジェクト) について覚える: 届く表示の並びは、いつも新しい。
 * だから、並びは書き換えない (型も `readonly`。src/logic/songContent.ts の `DrawnView`)。
 */
function indexed<T>(
  keyOf: (one: T) => AssetId,
  isIndexed: (one: T) => boolean = () => true,
): (all: readonly T[] | undefined, id: AssetId) => T | undefined {
  const made = new WeakMap<readonly T[], ReadonlyMap<AssetId, T>>();
  return (all, id) => {
    const known = all && made.get(all);
    if (known || !all) return known?.get(id);
    const index = new Map(all.filter((one) => isIndexed(one)).map((one) => [keyOf(one), one]));
    made.set(all, index);
    return index.get(id);
  };
}

/** 音声ファイル (`Project.assets`)。 */
export const assetIn = indexed<Asset>(({ id }) => id);
/** 音のまま鳴らすものの、読み込みの状態 (`View.samples`)。同じ音声ファイルを表にもしていれば、その状態は別にある。 */
export const sampleIn = indexed<SampleState>(
  ({ asset }) => asset,
  ({ form }) => form === "sound",
);
/** ウェーブテーブルの表にしたものの、読み込みの状態 (`View.samples`)。 */
export const tableIn = indexed<SampleState>(
  ({ asset }) => asset,
  ({ form }) => form === "table",
);
/** ディスクの上のファイルの状態 (`View.asset_files`)。 */
export const fileIn = indexed<AssetState>(({ asset }) => asset);
