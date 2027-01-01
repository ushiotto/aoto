import { expect, test } from "vitest";
import { note as noteOf } from "../test/fixtures";
import type { Note } from "../types";
import {
  cellAt,
  clampLowest,
  dragLouder,
  dragMove,
  dragResize,
  dragStretch,
  GRID_HEIGHT,
  gridLines,
  hiddenCount,
  highestOf,
  initialLowest,
  isVisible,
  laneSteps,
  noteBox,
  noteLeft,
  noteName,
  ROW_HEIGHT,
  ROWS,
  shifted,
  shiftOctave,
  stepCount,
  VELOCITY_HEIGHT,
  velocityAt,
  velocityBarHeight,
  velocityLefts,
} from "./rollMath";

test("note names", () => {
  expect(noteName(60)).toBe("C3");
  expect(noteName(41)).toBe("F1");
  expect(noteName(0)).toBe("C-2");
});

test("visible range follows the notes and stays inside 0-127", () => {
  expect(initialLowest([])).toBe(36);
  expect(initialLowest([41, 53])).toBe(39);
  expect(initialLowest([1])).toBe(0);
  expect(clampLowest(-12)).toBe(0);
  expect(clampLowest(200)).toBe(127 - (ROWS - 1));
});

test("click position maps to pitch and start", () => {
  // 16 ステップ、幅 320px → 1 ステップ 20px。一番上の行が一番高い音。
  expect(cellAt(0, 0, 320, 16, 36)).toEqual({ pitch: 36 + ROWS - 1, start: 0 });
  expect(cellAt(45, ROW_HEIGHT * (ROWS - 1) + 1, 320, 16, 36)).toEqual({ pitch: 36, start: 0.5 });
  expect(cellAt(319.9, 0, 320, 16, 36)?.start).toBe(3.75);
});

test("clicks outside the grid are ignored", () => {
  expect(cellAt(-1, 0, 320, 16, 36)).toBeNull();
  expect(cellAt(320, 0, 320, 16, 36)).toBeNull();
  expect(cellAt(0, ROW_HEIGHT * ROWS, 320, 16, 36)).toBeNull();
});

// 4 拍のクリップを幅 320px で表示 → 16 分音符 1 つが 20px。
const note = noteOf({ pitch: 48, start: 1, length: 0.25 });

/** 1 つだけを (x, y) px 動かした量。320 px が 4 拍。 */
const pull = (own: Note, x: number, y: number) =>
  dragMove(own, [own], { x, y }, { width: 320, clipBeats: 4, lowest: 36 });

test("a dragged note moves by sixteenths and semitones", () => {
  expect(pull(note, 0, 0)).toEqual({ beats: 0, pitch: 0 });
  expect(pull(note, 42, -ROW_HEIGHT * 2)).toEqual({ beats: 0.5, pitch: 2 });
  expect(pull(note, -9, ROW_HEIGHT)).toEqual({ beats: 0, pitch: -1 });
});

test("a dragged note stays inside the clip and the visible range, and keeps its place off the grid", () => {
  expect(shifted(note, pull(note, -1000, 1000))).toMatchObject({ pitch: 36, start: 0 });
  expect(shifted(note, pull(note, 1000, -1000))).toMatchObject({ pitch: 36 + ROWS - 1, start: 3.75 });
  const off = { ...note, start: 1.1 };
  expect(shifted(off, pull(off, -1000, 0)).start).toBeCloseTo(0.1);
  expect(shifted(off, pull(off, 1000, 0)).start).toBeCloseTo(3.85);
});

test("dragging the right edge changes the length", () => {
  expect(dragResize(note, 40, 320, 4)).toBe(0.75);
  expect(dragResize(note, -1000, 320, 4)).toBe(0.25);
  expect(dragResize({ ...note, length: 1 }, -40, 320, 4)).toBe(0.5);
  expect(dragResize({ ...note, length: 1 }, -1000, 320, 4)).toBe(0.25);
  // クリップの終わりより先には伸びない (1 拍目から 4 拍のクリップ → 最長 3 拍)。
  expect(dragResize(note, 1000, 320, 4)).toBe(3);
  expect(dragResize({ ...note, length: 0.4 }, -1000, 320, 4)).toBeCloseTo(0.15);
});

test("velocity lane maps height to 1-127", () => {
  expect(velocityAt(0)).toBe(127);
  expect(velocityAt(VELOCITY_HEIGHT)).toBe(1);
  expect(velocityAt(VELOCITY_HEIGHT / 2)).toBe(64);
  expect(velocityAt(-50)).toBe(127);
  expect(velocityAt(500)).toBe(1);
});

test("the visible range is two octaves and moves by octaves inside 0-127", () => {
  expect(GRID_HEIGHT).toBe(ROWS * ROW_HEIGHT);
  expect(highestOf(36)).toBe(59);
  expect(isVisible(36, 36)).toBe(true);
  expect(isVisible(59, 36)).toBe(true);
  expect(isVisible(35, 36)).toBe(false);
  expect(isVisible(60, 36)).toBe(false);
  expect(hiddenCount([{ pitch: 35 }, { pitch: 36 }, { pitch: 60 }], 36)).toBe(2);
  expect(shiftOctave(36, 1)).toBe(48);
  expect(shiftOctave(36, -1)).toBe(24);
  expect(shiftOctave(6, -1)).toBe(0);
  expect(shiftOctave(100, 1)).toBe(104);
});

test("the grid has one column per sixteenth and a strong line per beat", () => {
  expect(stepCount(4)).toBe(16);
  expect(stepCount(0.1)).toBe(1);
  expect(gridLines(16)).toEqual({ "--step": "6.25%", "--beat": "25%", "--row": `${ROW_HEIGHT}px` });
});

test("notes are placed by start, pitch and velocity, and clipped at the end of the clip", () => {
  const placed = noteBox({ id: 1, pitch: 59, start: 1, length: 0.5, velocity: 127 }, 4, 36);
  expect(placed).toEqual({ left: "25%", width: "12.5%", top: 0, height: ROW_HEIGHT, opacity: 1 });
  expect(noteBox({ id: 1, pitch: 36, start: 3.5, length: 2, velocity: 127 }, 4, 36)).toMatchObject({
    width: "12.5%",
    top: (ROWS - 1) * ROW_HEIGHT,
  });
  expect(noteBox({ id: 1, pitch: 36, start: 0, length: 1, velocity: 0 }, 4, 36).opacity).toBe(0.35);
  expect(noteLeft({ start: 3 }, 4)).toBe("75%");
  expect(velocityBarHeight(127)).toBe("100%");
  expect(velocityBarHeight(0)).toBe("0%");
});

test("a group is stretched until the shortest is a step or the first reaches the end; velocities stop at 1 and 127", () => {
  const area = { width: 320, clipBeats: 4 };
  const notes = [noteOf({ start: 0, length: 1, velocity: 20 }), noteOf({ start: 3, length: 0.5, velocity: 100 })];
  expect([-900, -20, 0, 20, 900].map((dx) => dragStretch(notes, dx, area))).toEqual([-0.25, -0.25, 0, 0.25, 0.5]);
  // もうクリップの終わりを越えているものがあれば、伸びない。
  const over = [...notes, noteOf({ start: 3, length: 2 })];
  expect([-20, 900].map((dx) => dragStretch(over, dx, area))).toEqual([-0.25, 0]);
  const by = (velocity: number) => notes.map((grabbed) => dragLouder(grabbed, notes, velocity));
  expect([by(1), by(30), by(127)]).toEqual([
    [-19, -19],
    [10, -19],
    [27, 27],
  ]);
});

test("the bars of a chord stand side by side, the lowest at the place of its notes", () => {
  const chord = [
    noteOf({ id: 1, pitch: 67, start: 1 }),
    noteOf({ id: 2, pitch: 60, start: 1 }),
    noteOf({ id: 3, pitch: 64, start: 1 }),
    noteOf({ id: 4, pitch: 60, start: 2 }),
    noteOf({ id: 5, pitch: 72, start: 2 }),
  ];
  // 1 拍目と 2 拍目のあいだは 25%: 3 本で分ければ、1 本に 8.33% まで。終わりまでの 50% は、2 本で分ける。
  expect(velocityLefts(chord, 4)).toEqual(
    new Map([
      [2, "25%"],
      [3, expect.stringMatching(/^calc\(25% \+ 1 \* min\(9px, 8\.33\d*%\)\)$/u)],
      [1, expect.stringMatching(/^calc\(25% \+ 2 \* min\(9px, 8\.33\d*%\)\)$/u)],
      [4, "50%"],
      [5, "calc(50% + 1 * min(9px, 25%))"],
    ]),
  );
});

test("レーンの格子は、長いクリップでも塗りつぶされない数まで、4 つずつまとめる", () => {
  expect([4, 128].map((beats) => laneSteps(beats))).toEqual([16, 512]);
  // 1,024 拍は 4 拍ごと、いちばん長い音のクリップ (16,384 拍) は 64 拍ごと。
  expect([1024, 16_384].map((beats) => laneSteps(beats))).toEqual([256, 256]);
});
