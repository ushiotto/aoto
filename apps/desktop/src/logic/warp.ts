// クリップの音が、曲のテンポでどう進むか: ファイルのフレームと拍の対応。DOM に依存しない。
//
// 決めるのは Rust (`aoto_core::Warp` と、エンジンの `Patch::of_clip`) で、答えの表 (src/bindings/CLIP_REGIONS.ts) と
// clipWave.test.ts が突き合わせる。ずれたら、こちらを直す。
import type { AssetSource, AudioClip, TimeSignature, WarpMarker } from "../types";
import type { WaveWindow } from "./waveWindow";

/** ファイルのフレームと、音の中の拍を、行き来する。 */
export interface BeatMap {
  beatAt: (frame: number) => number;
  frameAt: (beat: number) => number;
}

/** もとの速さで読むとき、ファイルの速さの何倍か (高さを変えると、変わる)。 */
export const speedOf = ({ transpose, fine }: AudioClip): number => 2 ** ((transpose + fine / 100) / 12);

/** もとの速さで読むとき、1 秒に読むフレーム数。 */
const paceOf = (audio: AudioClip, { sample_rate: rate }: AssetSource): number => rate * speedOf(audio);

/** いつも同じ速さ: 1 拍に `slope` フレーム。 */
const even = (slope: number): BeatMap => ({
  beatAt: (frame) => frame / slope,
  frameAt: (beat) => beat * slope,
});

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

/** もとのテンポ: 最初のマーカーから最後のマーカーまでの平均 (Rust の `Warp::tempo`)。2 つに満たなければ null。 */
export function ownTempo(markers: readonly WarpMarker[], { sample_rate: rate }: AssetSource): number | null {
  const [first, last] = [markers[0], markers.at(-1)];
  if (!first || !last || first === last) return null;
  return ((last.beat - first.beat) * 60 * rate) / (last.frame - first.frame);
}

/** 1 小節の拍。 */
export const barBeats = ({ numerator, denominator }: TimeSignature): number => (numerator * 4) / denominator;

/** 鳴らす区間が、拍子 `signature` で何小節か (Rust の `Warp::of_bars` の逆)。もとのテンポが無ければ null。 */
export function ownBars({ warp, region }: AudioClip, signature: TimeSignature): number | null {
  const map = markerMap(warp?.markers ?? []);
  return map && (map.beatAt(region.end) - map.beatAt(region.start)) / barBeats(signature);
}

/** 拍の線 1 本。 */
export interface BeatLine {
  /** 場所 (ファイルの長さを 1 とする)。 */
  at: number;
  /** 小節の頭か。 */
  bar: boolean;
}
/** 線の数 (両端も入れて) の上限。これより多ければ、1 小節・2 小節・4 小節ごと…と間引く: 残るのは、いつも小節の頭。 */
const MOST_LINES = 64;

/** 見ている範囲の、音の中の拍の線。ワープを入れていなければ、ない: 曲の拍と、音の拍がずれていく。 */
export function beatLines({ warp }: AudioClip, signature: TimeSignature, seen: WaveWindow): BeatLine[] {
  const map = warp?.enabled === true ? markerMap(warp.markers) : null;
  if (map === null) return [];
  const [from, to] = [map.beatAt(seen.start), map.beatAt(seen.end)];
  const bar = barBeats(signature);
  // 1 拍は、分母の音符 (Rust の `TimeSignature::beat_unit`)。
  let step = 4 / signature.denominator;
  const first = () => Math.ceil(from / step);
  const count = () => Math.max(0, Math.floor(to / step) - first() + 1);
  while (count() > MOST_LINES) step = step < bar ? bar : step * 2;
  return Array.from({ length: count() }, (_, index) => {
    const beat = (first() + index) * step;
    return { at: map.frameAt(beat) / seen.frames, bar: beat % bar === 0 };
  });
}
