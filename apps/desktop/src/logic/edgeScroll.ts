// ドラッグで一覧の端に着いたときの、スクロールの速さ。DOM に依存しない。横にスクロールするものは、左を上、右を下と読む。

/** 端から、ここまで近づいたらスクロールを始める (px)。 */
const EDGE = 28;
/** 始まりの速さと、端に着いたとき (か、その外) の速さ (px / 秒)。 */
const SPEED = { slow: 100, fast: 600 } as const;
/** 描くのがどれだけ遅れても、1 度に進めるのは、この時間のぶんまで (ミリ秒)。 */
const LONGEST = 100;

/** 高さ `y` のポインターが、`top` から `bottom` まで見えている一覧を動かす速さ (px / 秒)。上へは負。端から遠いか、見えるところがなければ 0。 */
export function edgeSpeed(y: number, { top, bottom }: { top: number; bottom: number }): number {
  const [up, down] = [y - top, bottom - y];
  const near = Math.min(up, down);
  if (near >= EDGE || bottom <= top) return 0;
  const depth = Math.min(1, 1 - near / EDGE);
  return (up < down ? -1 : 1) * (SPEED.slow + (SPEED.fast - SPEED.slow) * depth);
}

/** 速さ `speed` で `ms` ミリ秒に進む、まるまるの px と、次に持ち越す端数 `rest`。 */
export function edgeStep(speed: number, ms: number, rest: number): { by: number; rest: number } {
  if (speed === 0) return { by: 0, rest: 0 };
  const far = rest + (speed * Math.min(ms, LONGEST)) / 1000;
  const by = Math.trunc(far);
  return { by, rest: far - by };
}
