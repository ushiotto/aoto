import { expect, test } from "vitest";
import { clip, note } from "../test/fixtures";
import {
  addNote,
  clearClip,
  clearNotes,
  dragCommand,
  scaleClipLength,
  shownNotes,
  startDrag,
  updateDrag,
} from "./rollDrag";
import { ROW_HEIGHT } from "./rollMath";

const AT = { track: 2, scene: 3 };
// 4 拍のクリップを幅 320px で表示 → 16 分音符 1 つが 20px。
const AREA = { top: 10, width: 320, clipBeats: 4, lowest: 36 };
const ORIGINAL = note({ pitch: 48, start: 1, length: 0.25, velocity: 100 });
const PRESS = { x: 100, y: 100 };

test("a press that barely moves is still a click, and a click on a note removes it", () => {
  const pressed = startDrag("move", 0, ORIGINAL, PRESS);
  const nudged = updateDrag(pressed, { x: 101, y: 101 }, AREA);
  expect(nudged).toBe(pressed);
  expect(dragCommand(nudged, AT)).toEqual({ type: "note_remove", ...AT, note: 1 });
});

test("moving past the threshold moves the note by sixteenths and semitones", () => {
  const moved = updateDrag(startDrag("move", 4, ORIGINAL, PRESS), { x: 142, y: 100 - ROW_HEIGHT * 2 }, AREA);
  expect(moved.moved).toBe(true);
  expect(moved.to).toEqual({ ...ORIGINAL, pitch: 50, start: 1.5 });
  expect(dragCommand(moved, AT)).toEqual({ type: "note_move", ...AT, note: 5, pitch: 50, start: 1.5 });
});

test("a note dragged back to where it started sends nothing", () => {
  const away = updateDrag(startDrag("move", 0, ORIGINAL, PRESS), { x: 160, y: 100 }, AREA);
  const back = updateDrag(away, { x: 100, y: 100 }, AREA);
  expect(back.moved).toBe(true);
  expect(dragCommand(back, AT)).toBeNull();
});

test("dragging the right edge changes only the length", () => {
  const resized = updateDrag(startDrag("resize", 0, ORIGINAL, PRESS), { x: 140, y: 130 }, AREA);
  expect(resized.to).toEqual({ ...ORIGINAL, length: 0.75 });
  expect(dragCommand(resized, AT)).toEqual({ type: "note_set_length", ...AT, note: 1, length: 0.75 });
  expect(dragCommand(startDrag("resize", 0, ORIGINAL, PRESS), AT)).toBeNull();
});

test("the velocity lane follows the pointer height from the first press", () => {
  const pressed = updateDrag(startDrag("velocity", 0, ORIGINAL, PRESS), { x: 100, y: AREA.top }, AREA);
  expect(pressed.to.velocity).toBe(127);
  expect(dragCommand(pressed, AT)).toEqual({ type: "note_set_velocity", ...AT, note: 1, velocity: 127 });

  const same = updateDrag(startDrag("velocity", 0, note({ velocity: 127 }), PRESS), { x: 100, y: AREA.top }, AREA);
  expect(dragCommand(same, AT)).toBeNull();
});

test("only the dragged note is drawn in its new place", () => {
  const other = note({ pitch: 60 });
  const moved = updateDrag(startDrag("move", 1, ORIGINAL, PRESS), { x: 140, y: 100 }, AREA);
  expect(shownNotes([other, ORIGINAL], moved)).toEqual([other, { ...ORIGINAL, start: 1.5 }]);
  expect(shownNotes([other, ORIGINAL], null)).toEqual([other, ORIGINAL]);
});

test("toolbar and grid commands", () => {
  expect(addNote(AT, { pitch: 60, start: 0.5 })).toEqual({
    type: "note_add",
    ...AT,
    pitch: 60,
    start: 0.5,
    length: 0.25,
    velocity: 100,
  });
  expect(scaleClipLength(AT, clip({ length_beats: 4 }), 2)).toEqual({ type: "clip_set_length", ...AT, beats: 8 });
  expect(scaleClipLength(AT, clip({ length_beats: 4 }), 0.5)).toEqual({ type: "clip_set_length", ...AT, beats: 2 });
  expect(clearNotes(AT)).toEqual({ type: "notes_clear", ...AT });
  expect(clearClip(AT)).toEqual({ type: "clip_clear", ...AT });
});
