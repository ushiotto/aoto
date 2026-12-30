import { expect, test } from "vitest";
import { note } from "../test/fixtures";
import { choiceOf, type NoteChoice } from "./noteChoice";
import { frameBox, framed, liveFrame, pullFrame, startFrame } from "./noteFrame";

// 4 拍が 320 px。表示範囲は 36〜59 で、上の端が 59。
const NOTES = [
  note({ id: 100, pitch: 59, start: 0, length: 1 }),
  note({ id: 101, pitch: 57, start: 2, length: 0.25 }),
  note({ id: 102, pitch: 70, start: 0, length: 4 }),
  // 表示範囲の、すぐ下と、すぐ上。
  note({ id: 103, pitch: 35, start: 0, length: 4 }),
  note({ id: 104, pitch: 60, start: 0, length: 4 }),
];
const ids = (choice: NoteChoice | null) => [...(choice?.notes ?? [])].toSorted((a, b) => a - b);

const AREA = { clip: 50, clipBeats: 4, lowest: 36 };
const BOX = { left: 10, top: 20, width: 320 };
const ALONE = { choice: choiceOf(50, [102]), adds: false };
const pull = (from: [number, number], to: [number, number], held = ALONE) =>
  pullFrame(startFrame(AREA, { x: from[0] + 10, y: from[1] + 20 }, BOX, held), { x: to[0] + 10, y: to[1] + 20 }, BOX);

test("a frame chooses the visible notes it touches, whichever way it is pulled", () => {
  // A は 0〜80 px・上から 0〜8 px、B は 160〜180 px・16〜24 px。
  expect(ids(framed(pull([79, 7], [161, 17]), NOTES))).toEqual([100, 101]);
  expect(ids(framed(pull([161, 17], [79, 7]), NOTES))).toEqual([100, 101]);
  expect(framed(pull([80, 0], [159, 192]), NOTES)).toBeNull();
  expect(framed(pull([0, 8], [80, 15]), NOTES)).toBeNull();
  // 欄の外まで引いても、縁まで。
  expect(ids(framed(pull([1, 1], [900, 900]), NOTES))).toEqual([100, 101]);
});

test("Shift adds to the choice, and a pull that barely moves is still a click", () => {
  const held = { choice: choiceOf(50, [102]), adds: true };
  expect(ids(framed(pull([100, 0], [200, 30], held), NOTES))).toEqual([101, 102]);
  expect(pull([100, 0], [101, 1]).moved).toBe(false);
  const frame = pull([100, 0], [200, 30]);
  expect(liveFrame(frame, AREA)).toBe(frame);
  for (const change of [{ clip: 51 }, { clipBeats: 8 }, { lowest: 48 }])
    expect(liveFrame(frame, { ...AREA, ...change })).toBeNull();
});

test("a frame is drawn where it was pulled, whichever way", () => {
  const box = { left: "25%", width: "50%", top: 10, height: 20 };
  expect(frameBox(pull([80, 10], [240, 30]))).toEqual(box);
  expect(frameBox(pull([240, 30], [80, 10]))).toEqual(box);
});
