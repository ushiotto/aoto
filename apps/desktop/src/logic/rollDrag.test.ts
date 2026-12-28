import { expect, test } from "vitest";
import { clip, commandOf, note, project, track } from "../test/fixtures";
import { present } from "../test/present";
import type { Note } from "../types";
import {
  addNote,
  clearClip,
  clearNotes,
  dragCommand,
  dropNotes,
  liveDrag,
  NOTES,
  scaleClipLength,
  shownNotes,
  startDrag,
  updateDrag,
  type Drag,
} from "./rollDrag";
import { ROW_HEIGHT } from "./rollMath";

const TARGET = { track: 10, clip: 50 };
/** Command の中での書き方: トラックもクリップも ID。 */
const AT = { track: { id: 10 }, scene: { clip: 50 } };
// 4 拍のクリップを幅 320px で表示 → 16 分音符 1 つが 20px。
const AREA = { top: 10, width: 320, clipBeats: 4, lowest: 36 };
const ORIGINAL = note({ id: 100, pitch: 48, start: 1, length: 0.25, velocity: 100 });
const NOTE = { id: 100 };
const PRESS = { x: 100, y: 100 };

test("a press that barely moves is still a click, which sends nothing", () => {
  const pressed = startDrag("move", ORIGINAL, PRESS);
  const nudged = updateDrag(pressed, { x: 101, y: 101 }, AREA);
  expect(nudged).toBe(pressed);
  expect(dragCommand(nudged, TARGET)).toBeNull();
});

test("moving past the threshold moves the note by sixteenths and semitones", () => {
  const moved = updateDrag(startDrag("move", ORIGINAL, PRESS), { x: 142, y: 100 - ROW_HEIGHT * 2 }, AREA);
  expect(moved.moved).toBe(true);
  expect(moved.to).toEqual([{ ...ORIGINAL, pitch: 50, start: 1.5 }]);
  expect(dragCommand(moved, TARGET)).toEqual({ type: "note_move", ...AT, note: NOTE, pitch: 50, start: 1.5 });
});

test("a note dragged back to where it started sends nothing", () => {
  const away = updateDrag(startDrag("move", ORIGINAL, PRESS), { x: 160, y: 100 }, AREA);
  const back = updateDrag(away, { x: 100, y: 100 }, AREA);
  expect(back.moved).toBe(true);
  expect(dragCommand(back, TARGET)).toBeNull();
});

test("dragging the right edge changes only the length", () => {
  const resized = updateDrag(startDrag("resize", ORIGINAL, PRESS), { x: 140, y: 130 }, AREA);
  expect(resized.to).toEqual([{ ...ORIGINAL, length: 0.75 }]);
  expect(dragCommand(resized, TARGET)).toEqual({ type: "note_set_length", ...AT, note: NOTE, length: 0.75 });
  expect(dragCommand(startDrag("resize", ORIGINAL, PRESS), TARGET)).toBeNull();
});

test("the velocity lane follows the pointer height from the first press", () => {
  const pressed = updateDrag(startDrag("velocity", ORIGINAL, PRESS), { x: 100, y: AREA.top }, AREA);
  expect(pressed.to).toEqual([{ ...ORIGINAL, velocity: 127 }]);
  expect(dragCommand(pressed, TARGET)).toEqual({ type: "note_set_velocity", ...AT, note: NOTE, velocity: 127 });

  const same = updateDrag(startDrag("velocity", note({ velocity: 127 }), PRESS), { x: 100, y: AREA.top }, AREA);
  expect(dragCommand(same, TARGET)).toBeNull();
});

test("only the dragged note is drawn in its new place, wherever it stands in the clip", () => {
  const other = note({ id: 101, pitch: 60 });
  const moved = updateDrag(startDrag("move", ORIGINAL, PRESS), { x: 140, y: 100 }, AREA);
  expect(shownNotes([other, ORIGINAL], moved)).toEqual([other, { ...ORIGINAL, start: 1.5 }]);
  expect(shownNotes([other, ORIGINAL], null)).toEqual([other, ORIGINAL]);
  // CLI がノートを前に足して並びがずれても、動いて見えるのは同じ ID のノート。
  const added = note({ id: 102, pitch: 72 });
  expect(shownNotes([added, other, ORIGINAL], moved)).toEqual([added, other, { ...ORIGINAL, start: 1.5 }]);
});

test("a drag goes on only while its note is still in the clip", () => {
  const drag = startDrag("move", ORIGINAL, PRESS);
  expect(liveDrag(drag, [note({ id: 101 }), ORIGINAL])).toBe(drag);
  // CLI がそのノートを消した: 同じ位置に別のノートが残っていても、ドラッグは終わり。
  expect(liveDrag(drag, [note({ id: 101 })])).toBeNull();
  expect(liveDrag(drag, [])).toBeNull();
  expect(liveDrag(null, [ORIGINAL])).toBeNull();
});

// レビュー (#86): ノートが残っていれば続けていたので、CLI が同じノートを動かしても、ドラッグ中の姿がそれを隠し、
// 離すと、つかんだときの位置から決めた行き先で上書きしていた。
test("a drag ends when its note is no longer as it was grabbed", () => {
  const drag = startDrag("move", ORIGINAL, PRESS);
  // つかんだときと同じ値なら、別のオブジェクトでも続く (表示が届くたびに、ノートは作り直される)。
  expect(liveDrag(drag, [{ ...ORIGINAL }])).toBe(drag);
  for (const moved of [{ start: 2 }, { pitch: 55 }, { length: 0.5 }, { velocity: 64 }]) {
    expect(liveDrag(drag, [{ ...ORIGINAL, ...moved }]), JSON.stringify(moved)).toBeNull();
  }
  // 途中まで動かしたドラッグも、同じ。
  const dragged = updateDrag(drag, { x: 140, y: 100 }, AREA);
  expect(liveDrag(dragged, [ORIGINAL])).toBe(dragged);
  expect(liveDrag(dragged, [{ ...ORIGINAL, start: 2 }])).toBeNull();
});

const shiftOf = ({ by: { beats, pitch } }: Drag) => ({ beats, pitch });

// 0.1 拍から始まるノートは、格子から外れている。差を引き算で求めると、0.25 が丸まる。
const OFF = note({ id: 101, pitch: 60, start: 0.1, length: 0.5 });
const HIGH = note({ id: 102, pitch: 126, start: 2 });

test("a group moves as one, by the exact amount, and is named by id", () => {
  const drag = updateDrag(startDrag("move", OFF, PRESS, [ORIGINAL, OFF]), { x: 120, y: 100 + ROW_HEIGHT }, AREA);
  expect(drag.from).toEqual([OFF, ORIGINAL]);
  const command = { type: "notes_move", ...AT, notes: [{ id: 101 }, { id: 100 }], beats: 0.25, pitch: -1 };
  expect(dragCommand(drag, TARGET)).toEqual(command);
  expect(shownNotes([ORIGINAL, OFF], drag)).toEqual([
    { ...ORIGINAL, start: 1.25, pitch: 47 },
    { ...OFF, start: 0.1 + 0.25, pitch: 59 },
  ]);
});

test("a group stops as a whole at the ends of the clip, of the pitches and of the rows in view", () => {
  const pull = (grabbed: Note, x: number, y: number) =>
    shiftOf(updateDrag(startDrag("move", grabbed, PRESS, [ORIGINAL, OFF, HIGH]), { x, y }, AREA));
  // 左は 0.1 拍のものが、右は 2 拍のものが止める。上は、126 のものが 1 だけ。下は、掴んだものが見えているところまで。
  expect(pull(ORIGINAL, -900, 100)).toEqual({ beats: 0, pitch: 0 });
  expect(pull(ORIGINAL, 900, 100)).toEqual({ beats: 1.75, pitch: 0 });
  expect(pull(ORIGINAL, 100, -900)).toEqual({ beats: 0, pitch: 1 });
  expect(pull(ORIGINAL, 100, 900)).toEqual({ beats: 0, pitch: -12 });
});

test("the edge and the velocity bar of a group change all of them by the same amount", () => {
  const long = updateDrag(startDrag("resize", OFF, PRESS, [ORIGINAL]), { x: 140, y: 100 }, AREA);
  const notes = [{ id: 101 }, { id: 100 }];
  expect(long.to).toEqual([
    { ...OFF, length: 1 },
    { ...ORIGINAL, length: 0.75 },
  ]);
  expect(dragCommand(long, TARGET)).toEqual({ type: "notes_stretch", ...AT, notes, beats: 0.5 });
  const quiet = { ...OFF, velocity: 40 };
  const loud = updateDrag(startDrag("velocity", quiet, PRESS, [ORIGINAL]), { x: 100, y: AREA.top }, AREA);
  // 100 のものが 127 で止める。
  expect(loud.to).toEqual([
    { ...quiet, velocity: 67 },
    { ...ORIGINAL, velocity: 127 },
  ]);
  expect(dragCommand(loud, TARGET)).toEqual({ type: "notes_velocity", ...AT, notes, by: 27 });
  // もう端にいるものがあれば、何も変わらず、何も送らない。
  const full = startDrag("velocity", quiet, PRESS, [{ ...ORIGINAL, velocity: 127 }]);
  expect(dragCommand(updateDrag(full, { x: 100, y: AREA.top }, AREA), TARGET)).toBeNull();
});

test("a group drag ends when any of its notes is changed or gone, and what is let go is not sent then", () => {
  const drag = updateDrag(startDrag("move", ORIGINAL, PRESS, [OFF]), { x: 140, y: 100 }, AREA);
  const command = present(dragCommand(drag, TARGET));
  const holding = (notes: Note[]) =>
    project({ tracks: [track({ id: TARGET.track, clips: [clip({ id: TARGET.clip, notes }), null] })] });
  const sent = (notes: Note[]) => commandOf(dropNotes(drag, TARGET, command), holding(notes));
  expect([liveDrag(drag, [HIGH, OFF, ORIGINAL]), sent([HIGH, OFF, ORIGINAL])]).toEqual([drag, command]);
  for (const notes of [[ORIGINAL], [ORIGINAL, { ...OFF, velocity: 1 }]])
    expect([liveDrag(drag, notes), sent(notes)]).toEqual([null, null]);
});

const at = (own: Note, start: number) => ({ ...own, start });

test("what waits for its answer is compared note by note", () => {
  // 1 つめは 2 つとも、2 つめは 1 つだけを動かした。
  const seen = [[ORIGINAL, OFF], [at(ORIGINAL, 2), at(OFF, 1.1)], [at(ORIGINAL, 2)], [at(ORIGINAL, 3)]];
  expect(NOTES.isSeen?.([at(ORIGINAL, 3), at(OFF, 1.1)], seen)).toBe(true);
  expect(NOTES.isSeen?.([at(ORIGINAL, 3), at(OFF, 3)], seen)).toBe(false);
  expect(NOTES.own([ORIGINAL], [ORIGINAL, OFF])).toBeUndefined();
});

test("toolbar and grid commands", () => {
  expect(addNote(TARGET, { pitch: 60, start: 0.5 })).toEqual({
    type: "note_add",
    ...AT,
    pitch: 60,
    start: 0.5,
    length: 0.25,
    velocity: 100,
  });
  expect(clearNotes(TARGET)).toEqual({ type: "notes_clear", ...AT });
  expect(clearClip(TARGET)).toEqual({ type: "clip_clear", ...AT });
});

test("the clip length is scaled from the length the clip has when the command is made", () => {
  const holding = (beats: number) =>
    project({ tracks: [track({ id: TARGET.track, clips: [clip({ id: TARGET.clip, length_beats: beats }), null] })] });
  const double = scaleClipLength(TARGET, 2);
  expect(double(holding(4))).toEqual({ type: "clip_set_length", ...AT, beats: 8 });
  // 続けて押した 2 つめは、1 つめが通ったあとの長さから。
  expect(double(holding(8))).toEqual({ type: "clip_set_length", ...AT, beats: 16 });
  expect(scaleClipLength(TARGET, 0.5)(holding(4))).toEqual({ type: "clip_set_length", ...AT, beats: 2 });
  // クリップがもう無ければ、何も送らない。
  expect(double(project({ tracks: [track({ id: TARGET.track, clips: [null, null] })] }))).toBeNull();
  expect(double(project({ tracks: [] }))).toBeNull();
});
