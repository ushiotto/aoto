// トラックの音作りの項目を ± ボタンで動かすときの刻み。DOM に依存しない。

/** ビットクラッシャーのビット数の候補。0 はオフで、いちばん「細かい」側に置く。 */
const BITS = [1, 2, 3, 4, 5, 6, 8, 10, 12, 16];
/** ビットクラッシャーのサンプルレートの候補 (Hz)。 */
const RATES = [500, 1000, 2000, 4000, 6000, 8000, 11025, 16000, 22050];

export const MIN_CUTOFF_HZ = 20;
export const MAX_CUTOFF_HZ = 20000;

/** 候補の列を 1 つ進める。0 (オフ) は列のいちばん上にあるものとして扱う。 */
function step(list: number[], current: number, direction: -1 | 1): number {
  if (direction < 0) {
    const lower = list.filter((v) => current === 0 || v < current);
    return lower.at(-1) ?? list[0] ?? current;
  }
  if (current === 0) return 0;
  return list.find((v) => v > current) ?? 0;
}

export const stepBits = (bits: number, direction: -1 | 1) => step(BITS, bits, direction);
export const stepRate = (hz: number, direction: -1 | 1) => step(RATES, hz, direction);

/** カットオフを 1/3 オクターブ動かす。 */
export function stepCutoff(hz: number, direction: -1 | 1): number {
  const next = Math.round(hz * 2 ** (direction / 3));
  return Math.max(MIN_CUTOFF_HZ, Math.min(MAX_CUTOFF_HZ, next));
}

/** レゾナンスを 0.1 動かす (0〜1)。 */
export function stepResonance(amount: number, direction: -1 | 1): number {
  return Math.max(0, Math.min(1, Math.round((amount + direction * 0.1) * 10) / 10));
}

/** 周波数を短く表示する (950 → "950"、11025 → "11k"、1500 → "1.5k")。 */
export function formatHz(hz: number): string {
  if (hz < 1000) return String(Math.round(hz));
  const k = hz / 1000;
  return `${k >= 10 ? Math.round(k) : Math.round(k * 10) / 10}k`;
}
