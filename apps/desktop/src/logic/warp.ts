// クリップの音が、曲のテンポでどう進むか: ファイルのフレームと拍の対応。DOM に依存しない。
//
// 決めるのは Rust (`aoto_core::Warp` と、エンジンの `Patch::of_clip`) で、答えの表 (src/bindings/CLIP_REGIONS.ts) と
// clipWave.test.ts が突き合わせる。ずれたら、こちらを直す。
import type { AssetSource, AudioClip, WarpMarker } from "../types";

/** ファイルのフレームと、音の中の拍を、行き来する。 */
export interface BeatMap {
  beatAt: (frame: number) => number;
  frameAt: (beat: number) => number;
}

/** もとの速さで読むとき、1 秒に読むフレーム数 (高さを変えると、変わる)。 */
const paceOf = ({ transpose, fine }: AudioClip, { sample_rate: rate }: AssetSource): number =>
  rate * 2 ** ((transpose + fine / 100) / 12);

/** いつも同じ速さ: 1 拍に `slope` フレーム。 */
const even = (slope: number): BeatMap => ({ beatAt: (frame) => frame / slope, frameAt: (beat) => beat * slope });

/** マーカーのあいだはまっすぐで、外は、いちばん近い区間の傾きのまま続く。2 つに満たなければ null (Rust は作らない)。 */
export function markerMap(markers: readonly WarpMarker[]): BeatMap | null {
  const spans = markers.slice(1).flatMap((next, index) => {
    const from = markers[index];
    return from ? [{ from, next, slope: (next.frame - from.frame) / (next.beat - from.beat) }] : [];
  });
  const [first] = spans;
  if (!first) return null;
  const spanAt = (before: (marker: WarpMarker) => boolean) => spans.findLast(({ from }) => before(from)) ?? first;
  return {
    beatAt(frame) {
      const { from, slope } = spanAt((marker) => marker.frame <= frame);
      return from.beat + (frame - from.frame) / slope;
    },
    frameAt(beat) {
      const { from, slope } = spanAt((marker) => marker.beat <= beat);
      return from.frame + (beat - from.beat) * slope;
    },
  };
}

/** ワープなしで、もとの速さのまま、`tempo` の曲で鳴るときの対応。 */
export const ownMap = (audio: AudioClip, source: AssetSource, tempo: number): BeatMap =>
  even((paceOf(audio, source) * 60) / tempo);

/** `tempo` の曲で鳴るときの対応。ワープを入れてあればマーカーの、なければ、もとの速さのもの。 */
export function beatMap(audio: AudioClip, source: AssetSource, tempo: number): BeatMap {
  const warped = audio.warp?.enabled === true ? markerMap(audio.warp.markers) : null;
  return warped ?? ownMap(audio, source, tempo);
}
