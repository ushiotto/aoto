// 音の読み込みが進んだという知らせ (`samples_changed`) を、出している表示に当てる。知らせはプロジェクトを運ばないので、同じプロジェクトの
// 表示にだけ当てる。
import type { AssetState, SamplesChange, View } from "../types";
import { compareSeen, sequenceOf } from "./viewOrder";

/** ディスクの上のファイルの状態のうち、`files` にあるものを、それに替えたもの。無かったものは足す。 */
function withFiles(shown: readonly AssetState[], files: readonly AssetState[]): AssetState[] {
  const told = new Map(files.map((file) => [file.asset, file]));
  const known = new Set(shown.map(({ asset }) => asset));
  return [...shown.map((file) => told.get(file.asset) ?? file), ...files.filter(({ asset }) => !known.has(asset))];
}

/**
 * `view` に、知らせ `change` を当てたもの。当ててよいのは、`change.since` から `change.sequence` の手前までの番号の表示だけ
 * (`aoto_ipc::SamplesChange`):
 *
 * - それより新しい表示 (遅れて届いた知らせ) は、もっと新しい状態を運んできている。
 * - それより古い表示は、プロジェクトが違う: 自分の編集の答えが、まだ届いていない。当てずに取っておき、答えが届いたら当てる。
 * - 前の知らせが届いていなくても、`since` までの表示なら、これだけで追いつく。
 *
 * 当てた表示の番号は、知らせのもの: あとから届く、その番号の知らせ (再生位置など) が、この表示のものだと分かる。
 */
export function withSamples(view: View, change: SamplesChange | null): View {
  if (change === null || change.document !== view.document) return view;
  const drawn = sequenceOf(view);
  const since = sequenceOf({ sequence: change.since });
  const until = sequenceOf(change);
  if (drawn === null || since === null || until === null || drawn < since || drawn >= until) return view;
  const { sequence, samples, files } = change;
  return { ...view, sequence, samples, asset_files: withFiles(view.asset_files ?? [], files) };
}

/** 取っておく知らせ: 前のもの `kept` と、届いた `incoming` のうち、新しいほう。 */
export const newestSamples = (incoming: SamplesChange, kept: SamplesChange | null): SamplesChange =>
  kept === null || (compareSeen(incoming, kept) ?? 0) > 0 ? incoming : kept;
