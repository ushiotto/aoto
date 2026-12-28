// 波形の上のホイールとピンチを、見ている範囲の動きにする。DOM に依存しない。
import { slid, zoomed, type WaveWindow } from "./waveWindow";

/** ホイールの知らせのうち、使うものだけ。 */
export interface WheelMove {
  deltaX: number;
  deltaY: number;
  /** ピンチは、Ctrl を押したホイールとして届くことがある。 */
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
}

/** この動き (px) で、幅が 2 倍 (半分) になる。ピンチの 1 回の動きは小さいので、近くする。 */
const DOUBLING = { pinch: 60, wheel: 200 };
/** 1 回の知らせで進める、いちばん大きい倍率 (2 のべき)。目盛りのあるホイールは、1 度に大きく動く。 */
const MOST = 0.5;

/**
 * 範囲をどう変えるか。縦だけのホイールなら null: 欄のスクロールに使う。`share` は、ポインターのある、幅の中の位置。`width` は幅 (px)。
 */
export function wheelChange(
  { deltaX, deltaY, ctrlKey, metaKey, shiftKey }: WheelMove,
  share: number,
  width: number,
): ((seen: WaveWindow) => WaveWindow) | null {
  if (ctrlKey || metaKey) {
    const doublings = deltaY / (ctrlKey ? DOUBLING.pinch : DOUBLING.wheel);
    return (seen) => zoomed(seen, 2 ** Math.max(-MOST, Math.min(MOST, doublings)), share);
  }
  // macOS は、⇧ のあいだ、縦の動きを横の動きとして届ける。届けないものでも、同じに動かす。
  const across = shiftKey && deltaX === 0 ? deltaY : deltaX;
  if (width <= 0 || across === 0 || (!shiftKey && Math.abs(deltaX) <= Math.abs(deltaY))) return null;
  return (seen) => slid(seen, across / width);
}
