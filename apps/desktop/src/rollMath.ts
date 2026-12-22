// ピアノロールの座標計算。DOM に依存しないのでテストしやすい。

/** 1 マスの長さ (拍)。16 分音符。 */
export const STEP_BEATS = 0.25;
/** 一度に表示する音の高さの数 (2 オクターブ)。 */
export const ROWS = 24;
export const ROW_HEIGHT = 9;

const NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/** MIDI ノート番号を "C3" のような名前にする (60 = C3)。 */
export function noteName(pitch: number): string {
  return `${NAMES[pitch % 12]}${Math.floor(pitch / 12) - 2}`;
}

/** 表示範囲の下端を 0〜127 に収める。 */
export function clampLowest(lowest: number): number {
  return Math.max(0, Math.min(127 - (ROWS - 1), lowest));
}

/** クリップを開いたときに表示する一番低い音。ノートがあればそれが収まる位置、なければ C1。 */
export function initialLowest(pitches: number[]): number {
  return clampLowest(pitches.length ? Math.min(...pitches) - 2 : 36);
}

/** グリッド内のクリック位置を、ノートの高さと開始位置 (拍) に変換する。 */
export function cellAt(
  x: number,
  y: number,
  gridWidth: number,
  steps: number,
  lowest: number,
): { pitch: number; start: number } | null {
  if (gridWidth <= 0 || steps <= 0 || x < 0 || y < 0 || x >= gridWidth) return null;
  const row = Math.floor(y / ROW_HEIGHT);
  if (row >= ROWS) return null;
  const step = Math.min(steps - 1, Math.floor((x / gridWidth) * steps));
  return { pitch: lowest + (ROWS - 1 - row), start: step * STEP_BEATS };
}
