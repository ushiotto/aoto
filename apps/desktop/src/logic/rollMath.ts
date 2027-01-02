// ピアノロールの座標計算。DOM に依存しないのでテストしやすい。
import type { NewNote, Note, NoteId } from "../types";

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
  return clampLowest(pitches.length > 0 ? Math.min(...pitches) - 2 : 36);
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

type NoteShape = Pick<Note, "pitch" | "start" | "length">;

/** 横方向の移動量 (px) を 16 分音符の数にする。 */
function stepsMoved(dx: number, gridWidth: number, clipBeats: number): number {
  if (gridWidth <= 0) return 0;
  return Math.round(((dx / gridWidth) * clipBeats) / STEP_BEATS);
}

/** ノートをずらす量。 */
export interface Shift {
  beats: number;
  pitch: number;
}
export const shifted = (note: Note, { beats, pitch }: Shift): Note => ({
  ...note,
  start: note.start + beats,
  pitch: note.pitch + pitch,
});

/**
 * `grabbed` を掴んで (dx, dy) px ドラッグしたときに、`notes` (`grabbed` も入っている) のすべてをずらす量。
 * 横は 16 分音符単位、縦は 1 行 = 半音。どのノートもクリップと音の高さの範囲の外に出ず、掴んだものは表示範囲からも出ない: 1 つずつ端で止めると
 * 形が崩れるので、まとまりごと止める。グリッドに乗っていないノート (CLI で置いたもの) は、ずれを保ったまま動く。
 */
export function dragMove(
  grabbed: Note,
  notes: readonly Note[],
  { x, y }: { x: number; y: number },
  { width, clipBeats, lowest }: { width: number; clipBeats: number; lowest: number },
): Shift {
  const starts = notes.map(({ start }) => start);
  const pitches = notes.map(({ pitch }) => pitch);
  const first = Math.ceil(-Math.min(...starts) / STEP_BEATS);
  const last = Math.ceil((clipBeats - Math.max(...starts)) / STEP_BEATS) - 1;
  const down = Math.max(lowest - grabbed.pitch, -Math.min(...pitches));
  const up = Math.min(highestOf(lowest) - grabbed.pitch, 127 - Math.max(...pitches));
  return {
    // 0 を足すと、-0 が 0 になる。
    beats: Math.max(first, Math.min(last, stepsMoved(x, width, clipBeats))) * STEP_BEATS + 0,
    pitch: Math.max(down, Math.min(up, -Math.round(y / ROW_HEIGHT))) + 0,
  };
}

/** ノートの右端を dx px ドラッグしたときの長さ。16 分音符単位で、クリップの終わりまで。 */
export function dragResize(note: NoteShape, dx: number, gridWidth: number, clipBeats: number): number {
  const room = Math.max(STEP_BEATS, clipBeats - note.start);
  const first = Math.floor(-note.length / STEP_BEATS) + 1;
  const k = Math.max(first, stepsMoved(dx, gridWidth, clipBeats));
  return Math.min(room, note.length + k * STEP_BEATS);
}

/**
 * ノートの右端を `dx` px ドラッグしたときに、一緒に変える `notes` のすべての長さに足す拍数。16 分音符単位。どれも 0 より長く残り、
 * クリップの終わりを越えて伸びない: 1 つでも届いたら、全体が止まる。もう越えているもの (CLI で置いたもの) があれば、縮めるだけ。
 */
export function dragStretch(
  notes: readonly NoteShape[],
  dx: number,
  { width, clipBeats }: { width: number; clipBeats: number },
): number {
  const least = Math.floor(-Math.min(...notes.map(({ length }) => length)) / STEP_BEATS) + 1;
  const room = Math.min(...notes.map(({ start, length }) => clipBeats - start - length));
  const most = Math.max(0, Math.floor(room / STEP_BEATS));
  return Math.max(least, Math.min(most, stepsMoved(dx, width, clipBeats))) * STEP_BEATS + 0;
}

/** `grabbed` の強さを `velocity` にするとき、`notes` (`grabbed` も入っている) のすべてに足す量。どれも 1〜127 に残る。 */
export function dragLouder(grabbed: Note, notes: readonly Note[], velocity: number): number {
  const now = notes.map((note) => note.velocity);
  return Math.max(1 - Math.min(...now), Math.min(127 - Math.max(...now), velocity - grabbed.velocity)) + 0;
}

/** 強さの欄の中の縦位置 (px、上が 0) を velocity (1〜127) にする。 */
export function velocityAt(y: number): number {
  return Math.max(1, Math.min(127, Math.round((1 - y / VELOCITY_HEIGHT) * 127)));
}

/** グリッドの高さ (px)。 */
export const GRID_HEIGHT = ROWS * ROW_HEIGHT;

/** 表示範囲の上端の音。 */
export function highestOf(lowest: number): number {
  return lowest + ROWS - 1;
}

/** その高さの音が表示範囲に入っているか。 */
export function isVisible(pitch: number, lowest: number): boolean {
  return pitch >= lowest && pitch <= highestOf(lowest);
}

/** 表示範囲の外にあるノートの数。 */
export function hiddenCount(notes: Pick<Note, "pitch">[], lowest: number): number {
  return notes.filter((n) => !isVisible(n.pitch, lowest)).length;
}

/** 表示範囲をオクターブ単位で動かす。 */
export function shiftOctave(lowest: number, octaves: number): number {
  return clampLowest(lowest + octaves * 12);
}

/** クリップの長さ (拍) を 16 分音符の数にする。最低 1。 */
export function stepCount(clipBeats: number): number {
  return Math.max(1, Math.round(clipBeats / STEP_BEATS));
}

/** レーンの格子の数の上限。これより細かいと、線がつながって塗りつぶされる。 */
const MOST_LANE_STEPS = 512;

/** クリップの線のレーンに引く格子の数。長いクリップでは、16 分音符から拍、4 拍、16 拍と、4 つずつまとめる。 */
export function laneSteps(clipBeats: number): number {
  let steps = stepCount(clipBeats);
  while (steps > MOST_LANE_STEPS) steps /= 4;
  return steps;
}

/** グリッドの線の間隔。CSS 変数として `.roll-grid` に渡す。 */
export function gridLines(steps: number): { "--step": string; "--beat": string; "--row": string } {
  return { "--step": `${100 / steps}%`, "--beat": `${400 / steps}%`, "--row": `${ROW_HEIGHT}px` };
}

/** ノートの左端の位置 (クリップの幅に対する %)。 */
export function noteLeft(note: Pick<Note, "start">, clipBeats: number): string {
  return `${(note.start / clipBeats) * 100}%`;
}

/** 強さの棒 1 本を掴める幅 (px)。src/styles/roll.css の `.velocity` の幅。 */
const BAR_WIDTH = 9;

/**
 * 強さの棒の左端。同じ位置で始まるノート (和音) は、低い音から順に右へずらして、どれも掴めるようにする。次のノートの始まりか
 * クリップの終わりまでに入りきらなければ、そのあいだを等しく分ける。
 */
export function velocityLefts(notes: readonly Note[], clipBeats: number): Map<NoteId, string> {
  const chords = new Map<number, Note[]>();
  for (const note of notes) chords.set(note.start, [...(chords.get(note.start) ?? []), note]);
  const starts = [...chords.keys()].toSorted((a, b) => a - b);
  const lefts = new Map<NoteId, string>();
  for (const [at, start] of starts.entries()) {
    const chord = (chords.get(start) ?? []).toSorted((a, b) => a.pitch - b.pitch);
    const room = ((starts[at + 1] ?? clipBeats) - start) / clipBeats / chord.length;
    for (const [place, note] of chord.entries()) {
      const left = noteLeft(note, clipBeats);
      const step = `min(${BAR_WIDTH}px, ${Math.max(0, room) * 100}%)`;
      lefts.set(note.id, place === 0 ? left : `calc(${left} + ${place} * ${step})`);
    }
  }
  return lefts;
}

/** グリッド上のノートの置き場所。クリップの終わりからはみ出す分は描かない。 */
export function noteBox(
  note: Note | NewNote,
  clipBeats: number,
  lowest: number,
): { left: string; width: string; top: number; height: number; opacity: number } {
  return {
    left: noteLeft(note, clipBeats),
    width: `${(Math.min(note.length, clipBeats - note.start) / clipBeats) * 100}%`,
    top: (highestOf(lowest) - note.pitch) * ROW_HEIGHT,
    height: ROW_HEIGHT,
    opacity: 0.35 + 0.65 * (note.velocity / 127),
  };
}

/** 強さの棒の高さ (欄の高さに対する %)。 */
export function velocityBarHeight(velocity: number): string {
  return `${(velocity / 127) * 100}%`;
}
