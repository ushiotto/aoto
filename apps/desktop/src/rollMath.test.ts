import { expect, test } from "vitest";
import {
  cellAt,
  clampLowest,
  dragMove,
  dragResize,
  initialLowest,
  noteName,
  ROW_HEIGHT,
  ROWS,
  VELOCITY_HEIGHT,
  velocityAt,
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
const note = { pitch: 48, start: 1, length: 0.25 };

test("dragging a note moves it by sixteenths and semitones", () => {
  expect(dragMove(note, 0, 0, 320, 4, 36)).toEqual({ pitch: 48, start: 1 });
  expect(dragMove(note, 42, -ROW_HEIGHT * 2, 320, 4, 36)).toEqual({ pitch: 50, start: 1.5 });
  expect(dragMove(note, -9, ROW_HEIGHT, 320, 4, 36)).toEqual({ pitch: 47, start: 1 });
});

test("a dragged note stays inside the clip and the visible range", () => {
  expect(dragMove(note, -1000, 1000, 320, 4, 36)).toEqual({ pitch: 36, start: 0 });
  expect(dragMove(note, 1000, -1000, 320, 4, 36)).toEqual({ pitch: 36 + ROWS - 1, start: 3.75 });
  // グリッドからずれたノートは、ずれたまま動く。
  const off = { pitch: 48, start: 0.1, length: 0.25 };
  expect(dragMove(off, -1000, 0, 320, 4, 36).start).toBeCloseTo(0.1);
  expect(dragMove(off, 1000, 0, 320, 4, 36).start).toBeCloseTo(3.85);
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
