import { expect, test } from "vitest";
import { clip, note, project, track } from "../test/fixtures";
import {
  addNote,
  clearClip,
  clearNotes,
  dragCommand,
  liveDrag,
  scaleClipLength,
  shownNotes,
  startDrag,
  updateDrag,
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

test("a press that barely moves is still a click, and a click on a note removes it", () => {
  const pressed = startDrag("move", ORIGINAL, PRESS);
  const nudged = updateDrag(pressed, { x: 101, y: 101 }, AREA);
  expect(nudged).toBe(pressed);
  expect(dragCommand(nudged, TARGET)).toEqual({ type: "note_remove", ...AT, note: NOTE });
});

test("moving past the threshold moves the note by sixteenths and semitones", () => {
  const moved = updateDrag(startDrag("move", ORIGINAL, PRESS), { x: 142, y: 100 - ROW_HEIGHT * 2 }, AREA);
  expect(moved.moved).toBe(true);
  expect(moved.to).toEqual({ ...ORIGINAL, pitch: 50, start: 1.5 });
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
  expect(resized.to).toEqual({ ...ORIGINAL, length: 0.75 });
  expect(dragCommand(resized, TARGET)).toEqual({ type: "note_set_length", ...AT, note: NOTE, length: 0.75 });
  expect(dragCommand(startDrag("resize", ORIGINAL, PRESS), TARGET)).toBeNull();
});

test("the velocity lane follows the pointer height from the first press", () => {
  const pressed = updateDrag(startDrag("velocity", ORIGINAL, PRESS), { x: 100, y: AREA.top }, AREA);
  expect(pressed.to.velocity).toBe(127);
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
