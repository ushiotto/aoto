// ウェーブテーブルの、いまの位置とワープの波形 1 周期の絵。音は計算しない: 表の絵 (エンジンの答え) を、混ぜて曲げるだけ。
import { WAVE_LEVELS, WAVE_NARROWEST, WAVE_SHAPES } from "../parameters";
import type { Source } from "./sampler";

export const PLOT = { width: 1000, height: 100 };

/** 絵の高さ: 上の端が 0、下の端が 1。幅ごとに、低いところ、高いところの順。 */
const heights = (wave: string): number[] =>
  Array.from(wave, (letter) => 1 - WAVE_LEVELS.indexOf(letter) / (WAVE_LEVELS.length - 1));

/** もとの周期の `phase` が、曲げたあとに来る場所 (0 から 1)。前半が `half` に縮む。 */
export function bentTo(phase: number, warp: number): number {
  const half = 0.5 - (0.5 - WAVE_NARROWEST) * warp;
  return phase < 0.5 ? phase * 2 * half : half + (phase - 0.5) * 2 * (1 - half);
}

/** 波形の帯: 高いところを左から右へ、低いところを右から左へ結んで閉じる。1 周期の終わりは、頭と同じ高さ。 */
export function wavePath({ wt_table, wt_position, wt_warp }: Pick<Source, "wt_table" | "wt_position" | "wt_warp">) {
  const waves = WAVE_SHAPES[wt_table];
  // 音声ファイルから作った表の絵は、ここにはない。
  if (waves.length === 0) return "";
  const place = wt_position * (waves.length - 1);
  const first = Math.min(Math.floor(place), waves.length - 2);
  const [one = [], other = []] = waves.slice(first, first + 2).map((wave) => heights(wave));
  const mixed = one.map((height, index) => height + ((other[index] ?? height) - height) * (place - first));
  const columns = mixed.length / 2;
  /** `side` が 0 なら低いところ、1 なら高いところの点。 */
  const edge = (side: 0 | 1) =>
    Array.from({ length: columns + 1 }, (_, index) => {
      const x = bentTo(index / columns, wt_warp) * PLOT.width;
      const y = (mixed[(index % columns) * 2 + side] ?? 0) * PLOT.height;
      return `${Number(x.toFixed(2))} ${Number(y.toFixed(2))}`;
    });
  return `M${[...edge(1), ...edge(0).toReversed()].join("L")}Z`;
}
