// 割合 (0 から 1) を、画面では % で見せて、% で打つ。LFO の量と、ラックのマクロの位置。
/** 打ち込む欄にはじめに入れる文字。 */
export const percentEdit = (value: number): string => String(Number((value * 100).toFixed(2)));

/** % を値にする。 */
export const fromPercent = (percent: number): number => Number((percent / 100).toFixed(6));

/** 打った % を値にする。読めなければ null。範囲の外は、直さずに返す (アプリが理由を言って断る)。 */
export function typedPercent(typed: string): number | null {
  const text = typed.replace(/%\s*$/u, "").trim();
  const value = text === "" ? Number.NaN : Number(text);
  return Number.isFinite(value) ? fromPercent(value) : null;
}
