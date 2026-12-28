// ピアノロールのドラッグと、そこから送る Command。DOM に依存しない。
import type { ClipId, Note, NoteId, Project, TrackId } from "../types";
import type { Alone, Intent, ScreenCommand } from "./action";
import { contentOf, notesOf } from "./clips";
import type { Parts } from "./onWay";
import { DRAG_THRESHOLD, dragMove, dragResize, STEP_BEATS, velocityAt } from "./rollMath";

/** 編集しているクリップ。トラックもクリップも ID で指すので、並びが変わっても別のクリップを書き換えない。 */
export interface ClipTarget {
  track: TrackId;
  clip: ClipId;
}

/** Command の `track` / `scene` の書き方 (`id:7` / `clip:17`)。 */
const refs = (target: ClipTarget) => ({ track: { id: target.track }, scene: { clip: target.clip } });

export type DragKind = "move" | "resize" | "velocity";

interface Point {
  x: number;
  y: number;
}

/** ドラッグ中の見た目。画面だけの状態で、離したときに 1 コマンドだけ送る (Undo 履歴を汚さない)。 */
export interface Drag {
  kind: DragKind;
  /** 動かしているノートの ID */
  note: NoteId;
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

export function startDrag(kind: DragKind, note: Note, at: Point): Drag {
  return { kind, note: note.id, x: at.x, y: at.y, from: note, to: note, moved: false };
}

const sameNote = (a: Note, b: Note): boolean =>
  a.id === b.id && a.pitch === b.pitch && a.start === b.start && a.length === b.length && a.velocity === b.velocity;

/**
 * ドラッグが、まだ続けられるか。続けられるのは、動かしているノートが、つかんだときのまま (`from`) クリップにあるあいだだけ。
 * なくなっていたら (CLI が消した)・動かされていたら (CLI が同じノートを移した、長さや強さを変えた)、null。
 * そのドラッグは、そこで終わり: ドラッグ中の姿で CLI の変更を隠さず、離しても何も送らない
 * (つかんだときの位置から決めた行き先を、見ていない変更の上に書かない)。
 */
export function liveDrag(drag: Drag | null, notes: readonly Note[]): Drag | null {
  return drag !== null && notes.some((note) => sameNote(note, drag.from)) ? drag : null;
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
export const shownNotes = (notes: readonly Note[], drag: Drag | null): readonly Note[] =>
  drag === null ? notes : NOTES.put(notes, drag.to);

/**
 * 離したときに送る Command。動かさずに離したノートは削除、何も変わらなければ null。ノートは ID で指す。
 */
export function dragCommand(drag: Drag, target: ClipTarget): ScreenCommand | null {
  const { kind, from, to, moved } = drag;
  const note = { id: drag.note };
  if (kind === "move" && !moved) return { type: "note_remove", ...refs(target), note };
  if (kind === "move" && (to.pitch !== from.pitch || to.start !== from.start)) {
    return { type: "note_move", ...refs(target), note, pitch: to.pitch, start: to.start };
  }
  if (kind === "resize" && to.length !== from.length) {
    return { type: "note_set_length", ...refs(target), note, length: to.length };
  }
  if (kind === "velocity" && to.velocity !== from.velocity) {
    return { type: "note_set_velocity", ...refs(target), note, velocity: to.velocity };
  }
  return null;
}

const noteIn = (notes: readonly Note[], id: NoteId) => notes.find((note) => note.id === id);

/** ノートは ID で指すので、1 つずつ重ねる: ほかのノートをだれかが変えても、離したノートはそのまま。 */
export const NOTES: Parts<readonly Note[], Note> = {
  own: (notes, { id }) => noteIn(notes, id),
  put: (notes, part) => notes.map((note) => (note.id === part.id ? part : note)),
  same: sameNote,
};

/** 離したノートを変える `command` を送る。送るときに、ノートが掴んだときのままでなければ、送らない。 */
export const dropNote = ({ from }: Drag, { clip }: ClipTarget, command: ScreenCommand): Alone => ({
  alone: (project) => {
    const content = contentOf(project, clip);
    const now = content && noteIn(notesOf(content), from.id);
    return now && sameNote(now, from) ? command : null;
  },
});

/** 空いたマスをクリックして足すノート。長さは 16 分音符。 */
export const addNote = (target: ClipTarget, cell: Pick<Note, "pitch" | "start">): ScreenCommand => ({
  type: "note_add",
  ...refs(target),
  ...cell,
  length: STEP_BEATS,
  velocity: 100,
});

/** `project` の中の、いまのそのクリップ。もう無ければ undefined。 */
const currentClip = (project: Project, target: ClipTarget) =>
  project.tracks.find((track) => track.id === target.track)?.clips.find((clip) => clip?.id === target.clip);

/**
 * クリップの長さを、いまの長さの `factor` 倍にする (続けて押せば、押した数だけ倍になる)。クリップがもう無ければ、何も送らない。
 */
export const scaleClipLength =
  (target: ClipTarget, factor: number): Intent =>
  (project) => {
    const clip = currentClip(project, target);
    return clip ? { type: "clip_set_length", ...refs(target), beats: clip.length_beats * factor } : null;
  };

export const clearNotes = (target: ClipTarget): ScreenCommand => ({ type: "notes_clear", ...refs(target) });
export const clearClip = (target: ClipTarget): ScreenCommand => ({ type: "clip_clear", ...refs(target) });
