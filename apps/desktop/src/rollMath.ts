// ピアノロールの座標計算。DOM に依存しないのでテストしやすい。

/** 1 マスの長さ (拍)。16 分音符。 */
export const STEP_BEATS = 0.25;
/** 一度に表示する音の高さの数 (2 オクターブ)。 */
export const ROWS = 24;
export const ROW_HEIGHT = 8;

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

/** 強さ (velocity) を編集する欄の高さ (px)。 */
export const VELOCITY_HEIGHT = 34;
/** これより小さい動きはドラッグではなくクリックとして扱う (px)。 */
export const DRAG_THRESHOLD = 3;

interface NoteShape {
  pitch: number;
  start: number;
  length: number;
}

/** 横方向の移動量 (px) を 16 分音符の数にする。 */
function stepsMoved(dx: number, gridWidth: number, clipBeats: number): number {
  if (gridWidth <= 0) return 0;
  return Math.round(((dx / gridWidth) * clipBeats) / STEP_BEATS);
}

/**
 * ノートを (dx, dy) px ドラッグしたときの移動先。
 * 横は 16 分音符単位、縦は 1 行 = 半音。クリップと表示範囲の外には出ない。
 * グリッドに乗っていないノート (CLI で置いたもの) は、ずれを保ったまま動く。
 */
export function dragMove(
  note: NoteShape,
  dx: number,
  dy: number,
  gridWidth: number,
  clipBeats: number,
  lowest: number,
): { pitch: number; start: number } {
  const first = Math.ceil(-note.start / STEP_BEATS);
  const last = Math.ceil((clipBeats - note.start) / STEP_BEATS) - 1;
  const k = Math.max(first, Math.min(last, stepsMoved(dx, gridWidth, clipBeats)));
  const pitch = note.pitch - Math.round(dy / ROW_HEIGHT);
  return {
    pitch: Math.max(lowest, Math.min(lowest + ROWS - 1, pitch)),
    start: note.start + k * STEP_BEATS,
  };
}

/** ノートの右端を dx px ドラッグしたときの長さ。16 分音符単位で、クリップの終わりまで。 */
export function dragResize(note: NoteShape, dx: number, gridWidth: number, clipBeats: number): number {
  const room = Math.max(STEP_BEATS, clipBeats - note.start);
  const first = Math.floor(-note.length / STEP_BEATS) + 1;
  const k = Math.max(first, stepsMoved(dx, gridWidth, clipBeats));
  return Math.min(room, note.length + k * STEP_BEATS);
}

/** 強さの欄の中の縦位置 (px、上が 0) を velocity (1〜127) にする。 */
export function velocityAt(y: number): number {
  return Math.max(1, Math.min(127, Math.round((1 - y / VELOCITY_HEIGHT) * 127)));
}
