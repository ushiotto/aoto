import { expect, test } from "vitest";
import { cellAt, clampLowest, initialLowest, noteName, ROW_HEIGHT, ROWS } from "./rollMath";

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
