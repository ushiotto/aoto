// 長いものの、見ている範囲 (波形ならフレーム、曲なら拍)。場所と、見えている幅の中の位置との換算は、ここだけに書く。単位にも DOM にも依存しない。

/** 見ている範囲。端数がある: ポインターの下の場所を、動かさないため。 */
export interface Sight {
  start: number;
  end: number;
}

/** 範囲の限り: いちばん拡大したときの幅と、全体の長さ。 */
export interface Limits {
  closest: number;
  whole: number;
}

export const widthOf = ({ start, end }: Sight): number => end - start;
/** 場所 `at` の、見えている幅の中での位置 (左の端が 0、右の端が 1)。 */
export const shareAt = (seen: Sight, at: number): number => (at - seen.start) / widthOf(seen);
/** 見えている幅の `share` のところの場所。 */
export const placeAt = (seen: Sight, share: number): number => seen.start + share * widthOf(seen);
export const isSeen = ({ start, end }: Sight, at: number): boolean => at >= start && at <= end;

/** `start` から幅 `width`。全体からはみ出すなら、中へ寄せる。 */
export function placed(start: number, width: number, whole: number): Sight {
  const from = Math.max(0, Math.min(whole - width, start));
  return { start: from, end: from + width };
}

/** 幅を `factor` 倍にする (1 より小さいと、拡大)。`share` のところの場所は、端に当たらないかぎり動かない。変わらなければ、同じもの。 */
export function zoomed<T extends Sight>(seen: T, factor: number, share: number, { closest, whole }: Limits): T | Sight {
  const width = Math.min(whole, Math.max(Math.min(closest, whole), widthOf(seen) * factor));
  return width === widthOf(seen) ? seen : placed(placeAt(seen, share) - share * width, width, whole);
}

/** 見えている幅の `share` だけ右へ動かす。 */
export const slid = (seen: Sight, share: number, whole: number): Sight =>
  placed(placeAt(seen, share), widthOf(seen), whole);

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

/** ホイールの動きの意味: 幅を `zoom` 倍にするか、幅の `slide` だけ右へ動かすか。縦だけのホイールなら null: 欄のスクロールに使う。 */
export function wheelTurn(
  { deltaX, deltaY, ctrlKey, metaKey, shiftKey }: WheelMove,
  width: number,
): { zoom: number } | { slide: number } | null {
  if (ctrlKey || metaKey) {
    const doublings = deltaY / (ctrlKey ? DOUBLING.pinch : DOUBLING.wheel);
    return { zoom: 2 ** Math.max(-MOST, Math.min(MOST, doublings)) };
  }
  // macOS は、⇧ のあいだ、縦の動きを横の動きとして届ける。届けないものでも、同じに動かす。
  const across = shiftKey && deltaX === 0 ? deltaY : deltaX;
  if (width <= 0 || across === 0 || (!shiftKey && Math.abs(deltaX) <= Math.abs(deltaY))) return null;
  return { slide: across / width };
}
