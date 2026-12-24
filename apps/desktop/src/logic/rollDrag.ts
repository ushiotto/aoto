// ピアノロールのドラッグと、そこから送る Command。DOM に依存しない。
import type { Clip, Command, Note } from "../types";
import { DRAG_THRESHOLD, dragMove, dragResize, STEP_BEATS, velocityAt } from "./rollMath";
import type { ClipAt } from "./session";

export type DragKind = "move" | "resize" | "velocity";

interface Point {
  x: number;
  y: number;
}

/** ドラッグ中の見た目。画面だけの状態で、離したときに 1 コマンドだけ送る (Undo 履歴を汚さない)。 */
export interface Drag {
  kind: DragKind;
  /** ノートの添字 (0 始まり) */
  index: number;
  /** 押した位置 */
  x: number;
  y: number;
  /** 動かす前のノート */
  from: Note;
  /** いま表示している姿 */
  to: Note;
  /** しきい値を超えて動いたか (超えなければクリック扱い) */
  moved: boolean;
}

/** ドラッグしている欄 (グリッドか強さの欄) の位置と、表示中の範囲。 */
export interface DragArea {
  top: number;
  width: number;
  clipBeats: number;
  lowest: number;
}

export function startDrag(kind: DragKind, index: number, note: Note, at: Point): Drag {
  return { kind, index, x: at.x, y: at.y, from: note, to: note, moved: false };
}

/** ポインターの位置から、ドラッグ中のノートの姿を決める。 */
export function updateDrag(drag: Drag, pointer: Point, area: DragArea): Drag {
  const dx = pointer.x - drag.x;
  const dy = pointer.y - drag.y;
  if (drag.kind === "velocity") {
    return { ...drag, moved: true, to: { ...drag.from, velocity: velocityAt(pointer.y - area.top) } };
  }
  const moved = drag.moved || Math.hypot(dx, dy) >= DRAG_THRESHOLD;
  if (!moved) return drag;
  if (drag.kind === "resize") {
    return { ...drag, moved, to: { ...drag.from, length: dragResize(drag.from, dx, area.width, area.clipBeats) } };
  }
  return {
    ...drag,
    moved,
    to: { ...drag.from, ...dragMove(drag.from, dx, dy, area.width, area.clipBeats, area.lowest) },
  };
}

/** ドラッグ中のノートは動かしている途中の姿にして返す。 */
export function shownNotes(notes: Note[], drag: Drag | null): Note[] {
  return notes.map((note, i) => (drag?.index === i ? drag.to : note));
}

/**
 * 離したときに送る Command。動かさずに離したノートは削除、何も変わらなければ null。
 */
export function dragCommand(drag: Drag, at: ClipAt): Command | null {
  const { kind, from, to, moved } = drag;
  const note = drag.index + 1;
  if (kind === "move" && !moved) return { type: "note_remove", ...at, note };
  if (kind === "move" && (to.pitch !== from.pitch || to.start !== from.start)) {
    return { type: "note_move", ...at, note, pitch: to.pitch, start: to.start };
  }
  if (kind === "resize" && to.length !== from.length) {
    return { type: "note_set_length", ...at, note, length: to.length };
  }
  if (kind === "velocity" && to.velocity !== from.velocity) {
    return { type: "note_set_velocity", ...at, note, velocity: to.velocity };
  }
  return null;
}

/** 空いたマスをクリックして足すノート。長さは 16 分音符。 */
export const addNote = (at: ClipAt, cell: Pick<Note, "pitch" | "start">): Command => ({
  type: "note_add",
  ...at,
  ...cell,
  length: STEP_BEATS,
  velocity: 100,
});

/** クリップの長さを `factor` 倍にする。 */
export const scaleClipLength = (at: ClipAt, clip: Clip, factor: number): Command => ({
  type: "clip_set_length",
  ...at,
  beats: clip.length_beats * factor,
});

export const clearNotes = (at: ClipAt): Command => ({ type: "notes_clear", ...at });
export const clearClip = (at: ClipAt): Command => ({ type: "clip_clear", ...at });
