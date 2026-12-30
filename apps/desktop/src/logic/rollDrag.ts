// ピアノロールのドラッグと、そこから送る Command。DOM に依存しない。
import type { ClipId, NewNote, Note, NoteId, TrackId } from "../types";
import type { Alone, Intent, ScreenCommand } from "./action";
import { clipIn, contentOf, notesOf } from "./clips";
import type { Parts } from "./onWay";
import {
  DRAG_THRESHOLD,
  dragLouder,
  dragMove,
  dragResize,
  dragStretch,
  shifted,
  STEP_BEATS,
  velocityAt,
  type Shift,
} from "./rollMath";

/** 編集しているクリップ。トラックもクリップも ID で指すので、並びが変わっても別のクリップを書き換えない。 */
export interface ClipTarget {
  track: TrackId;
  clip: ClipId;
}

/** Command の `track` / `scene` の書き方 (`id:7` / `clip:17`)。 */
export const refs = (target: ClipTarget) => ({ track: { id: target.track }, scene: { clip: target.clip } });

export type DragKind = "move" | "resize" | "velocity";

interface Point {
  x: number;
  y: number;
}

/** 掴んだノートすべてに足す量。ドラッグの種類ごとに、使うところだけが 0 でない。 */
interface Amount extends Shift {
  length: number;
  velocity: number;
}
const NOTHING: Amount = { beats: 0, pitch: 0, length: 0, velocity: 0 };
const changed = (note: Note, by: Amount): Note => ({
  ...shifted(note, by),
  length: note.length + by.length,
  velocity: note.velocity + by.velocity,
});

/** ドラッグ中の見た目。画面だけの状態で、離したときに 1 コマンドだけ送る (Undo 履歴を汚さない)。 */
export interface Drag {
  kind: DragKind;
  /** 掴んだノートの ID。 */
  note: NoteId;
  /** 押した位置 */
  x: number;
  y: number;
  /** 動かす前のノート。掴んだものと、一緒に動かすもの (選んでいるもの)。 */
  from: readonly Note[];
  /** いま表示している姿。`from` と同じ並び。 */
  to: readonly Note[];
  /** 変えた量。姿の差から求めると、格子から外れたノートで丸まる。 */
  by: Amount;
  /** Option を押している: 動かさずに、写しを置く。 */
  copying: boolean;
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

/** `grabbed` を掴む。`others` は、一緒に動かすもの (`grabbed` が入っていてもよい)。 */
export function startDrag(kind: DragKind, grabbed: Note, at: Point, others: readonly Note[] = []): Drag {
  const from = [grabbed, ...others.filter(({ id }) => id !== grabbed.id)];
  return { kind, note: grabbed.id, x: at.x, y: at.y, from, to: from, by: NOTHING, copying: false, moved: false };
}

export const sameNote = (a: Note, b: Note): boolean =>
  a.id === b.id && a.pitch === b.pitch && a.start === b.start && a.length === b.length && a.velocity === b.velocity;
const sameNotes = (a: readonly Note[], b: readonly Note[]): boolean =>
  a.length === b.length &&
  a.every((own, at) => {
    const other = b[at];
    return other !== undefined && sameNote(own, other);
  });

const byId = (notes: readonly Note[]) => new Map(notes.map((note) => [note.id, note]));

/**
 * ノートは ID で指すので、1 つずつ重ねる: ほかのノートをだれかが変えても、離したノートはそのまま。替わるところは、一緒に動かしたノートの集まりで、
 * 1 つでも消えていれば、もう無い。
 */
export const NOTES: Parts<readonly Note[], readonly Note[]> = {
  own(notes, part) {
    const now = byId(notes);
    const own = part.flatMap(({ id }) => now.get(id) ?? []);
    return own.length === part.length ? own : undefined;
  },
  put(notes, part) {
    const next = byId(part);
    return notes.map((note) => next.get(note.id) ?? note);
  },
  same: sameNotes,
  isSeen(now, seen) {
    const looks = new Map<NoteId, Note[]>();
    for (const look of seen.flat()) looks.set(look.id, [...(looks.get(look.id) ?? []), look]);
    return now.every((note) => looks.get(note.id)?.some((look) => sameNote(look, note)) === true);
  },
};

/** ノート `from` のすべてが、そのままの姿で `notes` にあるか。 */
const isThere = (notes: readonly Note[], from: readonly Note[]): boolean => {
  const own = NOTES.own(notes, from);
  return own !== undefined && sameNotes(own, from);
};

/**
 * ドラッグが、まだ続けられるか。続けられるのは、動かしているノートのどれもが、つかんだときのまま (`from`) クリップにあるあいだだけ。
 * 1 つでも、なくなっていたら (CLI が消した)・動かされていたら (CLI が同じノートを移した、長さや強さを変えた)、null。
 * そのドラッグは、そこで終わり: ドラッグ中の姿で CLI の変更を隠さず、離しても何も送らない
 * (つかんだときの位置から決めた行き先を、見ていない変更の上に書かない)。
 */
export const liveDrag = (drag: Drag | null, notes: readonly Note[]): Drag | null =>
  drag !== null && isThere(notes, drag.from) ? drag : null;

/** ポインターの位置から、ドラッグ中のノートの姿を決める。 */
export function updateDrag(drag: Drag, pointer: Point, area: DragArea): Drag {
  const pull = { x: pointer.x - drag.x, y: pointer.y - drag.y };
  const moved = drag.moved || drag.kind === "velocity" || Math.hypot(pull.x, pull.y) >= DRAG_THRESHOLD;
  const [grabbed] = drag.from;
  if (!moved || grabbed === undefined) return drag;
  // 1 つの右端は、格子から外れていても、クリップの終わりにぴったり合う。
  if (drag.kind === "resize" && drag.from.length === 1)
    return { ...drag, moved, to: [{ ...grabbed, length: dragResize(grabbed, pull.x, area.width, area.clipBeats) }] };
  const by = { ...NOTHING, ...amountOf(drag, grabbed, pull, { pointer, area }) };
  return { ...drag, moved, by, to: drag.from.map((note) => changed(note, by)) };
}

/** ポインターの位置から、まとまりのすべてに足す量。どれか 1 つでも範囲の端に届けば、全体が止まる。 */
function amountOf(
  { kind, from }: Drag,
  grabbed: Note,
  pull: Point,
  { pointer, area }: { pointer: Point; area: DragArea },
): Partial<Amount> {
  if (kind === "velocity") return { velocity: dragLouder(grabbed, from, velocityAt(pointer.y - area.top)) };
  return kind === "resize" ? { length: dragStretch(from, pull.x, area) } : dragMove(grabbed, from, pull, area);
}

/** Option を押した・放した。写せるのは、ノートそのものを掴んだときだけ。 */
export const withOption = (drag: Drag, held: boolean): Drag =>
  drag.kind !== "move" || drag.copying === held ? drag : { ...drag, copying: held };

/** 離したら足される写し。写していなければ空。もとのノートは動かない。 */
export const copiesOf = (drag: Drag | null): readonly Note[] => (drag?.copying === true && drag.moved ? drag.to : []);

/** 動かしているノート。写しているあいだは、どれも動かない。 */
export const movingIn = (drag: Drag | null): ReadonlySet<NoteId> =>
  new Set(drag === null || drag.copying ? [] : drag.from.map(({ id }) => id));

/** ドラッグ中のノートは動かしている途中の姿にして返す。 */
export const shownNotes = (notes: readonly Note[], drag: Drag | null): readonly Note[] =>
  drag === null || drag.copying ? notes : NOTES.put(notes, drag.to);

/** ノートの並びの、Command の中での書き方。 */
export const named = (notes: readonly Note[]) => notes.map(({ id }) => ({ id }));

/** `notes` を同じだけずらす。1 つなら、行き先を言う 1 つ用の Command。 */
export function moveCommand(target: ClipTarget, notes: readonly Note[], by: Shift): ScreenCommand {
  const [note, ...others] = notes;
  if (note === undefined || others.length > 0)
    return { type: "notes_move", ...refs(target), notes: named(notes), beats: by.beats, pitch: by.pitch };
  const { pitch, start } = shifted(note, by);
  return { type: "note_move", ...refs(target), note: { id: note.id }, pitch, start };
}

/** `notes` の強さを同じだけ変える。1 つなら、変えたあとの強さを言う 1 つ用の Command。 */
export function louderCommand(target: ClipTarget, notes: readonly Note[], by: number): ScreenCommand {
  const [note, ...others] = notes;
  return note === undefined || others.length > 0
    ? { type: "notes_velocity", ...refs(target), notes: named(notes), by }
    : { type: "note_set_velocity", ...refs(target), note: { id: note.id }, velocity: note.velocity + by };
}

/** `notes` の写しを、同じだけずらしたところに足す。 */
export const copyCommand = (target: ClipTarget, notes: readonly Note[], { beats, pitch }: Shift): ScreenCommand => ({
  type: "notes_copy",
  ...refs(target),
  notes: named(notes),
  beats,
  pitch,
});
/** `notes` を足す。 */
export const pasteCommand = (target: ClipTarget, notes: readonly NewNote[]): ScreenCommand => ({
  type: "notes_add",
  ...refs(target),
  notes: [...notes],
});

/** `notes` を消す。 */
export function removeCommand(target: ClipTarget, notes: readonly Note[]): ScreenCommand {
  const [note, ...others] = notes;
  return note === undefined || others.length > 0
    ? { type: "notes_remove", ...refs(target), notes: named(notes) }
    : { type: "note_remove", ...refs(target), note: { id: note.id } };
}

/** 離したときに送る Command。何も変わらなければ (動かさずに離したものも) null。ノートは ID で指す。 */
export function dragCommand({ kind, from, to, by, copying }: Drag, target: ClipTarget): ScreenCommand | null {
  const [old, now] = [from[0], to[0]];
  if (old === undefined || now === undefined || sameNote(old, now)) return null;
  if (copying) return copyCommand(target, from, by);
  const note = { id: old.id };
  if (kind === "velocity") return louderCommand(target, from, by.velocity);
  if (kind === "resize" && from.length > 1)
    return { type: "notes_stretch", ...refs(target), notes: named(from), beats: by.length };
  if (kind === "resize") return { type: "note_set_length", ...refs(target), note, length: now.length };
  return moveCommand(target, from, by);
}

/** 離したノートを変える `command` を送る。送るときに、ノートのどれかが掴んだときのままでなければ、送らない。 */
export const dropNotes = ({ from }: Drag, { clip }: ClipTarget, command: ScreenCommand): Alone => ({
  alone: (project) => {
    const content = contentOf(project, clip);
    return content !== null && isThere(notesOf(content), from) ? command : null;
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

/**
 * クリップの長さを、いまの長さの `factor` 倍にする (続けて押せば、押した数だけ倍になる)。クリップがもう無ければ、何も送らない。
 */
export const scaleClipLength =
  (target: ClipTarget, factor: number): Intent =>
  (project) => {
    const found = clipIn(project, target.clip);
    if (found?.track.id !== target.track) return null;
    return { type: "clip_set_length", ...refs(target), beats: found.clip.length_beats * factor };
  };

export const clearNotes = (target: ClipTarget): ScreenCommand => ({ type: "notes_clear", ...refs(target) });
export const clearClip = (target: ClipTarget): ScreenCommand => ({ type: "clip_clear", ...refs(target) });
