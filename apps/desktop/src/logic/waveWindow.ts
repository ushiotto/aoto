// 波形の、見ている範囲 (ファイルのフレーム)。換算と動かし方は src/logic/window.ts。DOM に依存しない。
//
// 範囲は画面だけのもの: プロジェクトにも Undo にも CLI にも入らない (スクロールと同じ)。
import { OUTLINE_LIMIT } from "../parameters";
import type { OutlinePart, SampleOutline } from "../types";
import type { Stretch } from "./waveform";
import { isSeen, placeAt, placed, shareAt, slid as slidIn, widthOf, zoomed as zoomedIn, type Sight } from "./window";

export { isSeen, shareAt };

/** 見ている範囲 (フレーム。端数がある: ポインターの下の場所を、動かさないため) と、音の長さ。 */
export interface WaveWindow extends Sight {
  frames: number;
}

/** 幅いっぱいまで拡大したときの、見えるフレーム数。 */
export const CLOSEST = 256;
/** 尋ねる範囲をそろえる幅は、見ている範囲より長い 2 のべきの、これだけ分の 1。少し動かしても、同じ絵で足りる。 */
const STEPS = 8;

export const wholeOf = (frames: number): WaveWindow => ({ start: 0, end: frames, frames });
export const isWhole = ({ start, end, frames }: WaveWindow): boolean => start <= 0 && end >= frames;

/** 見えている幅の `share` のところの場所。 */
export const frameAt = (seen: WaveWindow, share: number): number => placeAt(seen, share);
/** 見えている幅の端までに収めた位置。 */
export const edgedShare = (seen: WaveWindow, frame: number): number => Math.max(0, Math.min(1, shareAt(seen, frame)));
/** 見えている幅が、音の長さのどれだけか。 */
export const partSeen = (seen: WaveWindow): number => widthOf(seen) / seen.frames;

/** 幅を `factor` 倍にする (1 より小さいと、拡大)。`share` のところの場所は、端に当たらないかぎり動かない。 */
export function zoomed(seen: WaveWindow, factor: number, share: number): WaveWindow {
  const { frames } = seen;
  const next = zoomedIn(seen, factor, share, { closest: CLOSEST, whole: frames });
  return next === seen ? seen : { ...next, frames };
}

/** 見えている幅の `share` だけ右へ動かす。 */
export const slid = (seen: WaveWindow, share: number): WaveWindow => ({
  ...slidIn(seen, share, seen.frames),
  frames: seen.frames,
});

/** `frame` が見えるように動かす。もう見えていれば、そのまま。見えていなければ、真ん中に置く。 */
export const revealing = (seen: WaveWindow, frame: number): WaveWindow =>
  isSeen(seen, frame)
    ? seen
    : { ...placed(frame - widthOf(seen) / 2, widthOf(seen), seen.frames), frames: seen.frames };

/** この範囲を描くために尋ねるところ。全体なら null (全体の絵で足りる)。少なくとも 3 分の 2 は、見えているところになる。 */
export function partOf(seen: WaveWindow): OutlinePart | null {
  if (isWhole(seen)) return null;
  const step = Math.max(1, 2 ** Math.ceil(Math.log2(widthOf(seen))) / STEPS);
  return {
    start: Math.floor(seen.start / step) * step,
    end: Math.min(seen.frames, Math.ceil(seen.end / step) * step),
    points: OUTLINE_LIMIT,
  };
}

/** 1 点が何フレームか。 */
export const grainOf = ({ span, points }: SampleOutline): number =>
  (span.end - span.start) / Math.max(1, points.length);

/** 音の長さを 1 とする区間を、見えている幅の中の位置に。まったく見えないなら null。 */
export function seenStretch(seen: WaveWindow, { from, to }: Stretch): Stretch | null {
  const [left, right] = [shareAt(seen, from * seen.frames), shareAt(seen, to * seen.frames)];
  return right < 0 || left > 1 ? null : { from: Math.max(0, left), to: Math.min(1, right) };
}
