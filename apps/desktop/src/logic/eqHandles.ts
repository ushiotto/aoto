// EQ の曲線の上のハンドル: 置く場所、読み上げ、掴んだときに動かすもの。DOM に依存しない。
import type { EqSettings, ParamId } from "../types";
import { heightOf, isOn, numberIn, RANGE_DB, type Band } from "./eqCurve";
import { exact, positionOf, showParam } from "./paramValue";

/** ハンドルの、枠の中での位置 (0 から 1)。カットは 0 dB の線の上。 */
export function handleAt(settings: EqSettings, band: Band): { x: number; y: number } {
  return {
    x: positionOf(band.hz, numberIn(settings, band.hz)),
    y: heightOf(band.db === null ? 0 : numberIn(settings, band.db)),
  };
}

/** ハンドルの縦の動き (枠の高さを 1 とする、下が正) を、ゲインのつまみの動きにする倍率。 */
const GAIN_TRAVEL = (RANGE_DB * 2) / 48;

/** バンドの周波数 (画面に出す数)。 */
export const hzOf = (settings: EqSettings, band: Band): number => exact(numberIn(settings, band.hz));

const percent = (share: number) => `${Math.round(share * 10_000) / 100}%`;
/** ハンドルを置く場所 (CSS)。 */
export function handleStyle(settings: EqSettings, band: Band): { left: string; top: string } {
  const { x, y } = handleAt(settings, band);
  return { left: percent(x), top: percent(y) };
}

/** ハンドルの読み上げとツールチップ (`500 Hz、-6 dB、Q 1、切`)。 */
export function bandText(settings: EqSettings, band: Band): string {
  const texts = [showParam(band.hz, numberIn(settings, band.hz)).full];
  if (band.db !== null) texts.push(showParam(band.db, numberIn(settings, band.db)).full);
  texts.push(`Q ${showParam(band.q, numberIn(settings, band.q)).full}`);
  if (!isOn(settings, band)) texts.push("切");
  return texts.join("、");
}

/** 掴んだハンドルが動かすパラメータ: ふつうは周波数とゲイン (カットは周波数だけ)、⌥ なら Q。 */
export function handleParams(band: Band, q: boolean): ParamId[] {
  if (q) return [band.q];
  return band.db === null ? [band.hz] : [band.hz, band.db];
}

/** ポインターの位置を、{@link handleParams} の向きごとの位置にする。`box` は枠の大きさ。上が大きい。 */
export function handleReading(
  band: Band,
  q: boolean,
  at: { x: number; y: number },
  box: { width: number; height: number },
): number[] {
  const up = -at.y / box.height;
  if (q) return [up];
  const along = at.x / box.width;
  return band.db === null ? [along] : [along, up * GAIN_TRAVEL];
}
