import { expect, test } from "vitest";
import { clip, note } from "../test/fixtures";
import { present } from "../test/present";
import { chosenIn, chosenText, choiceOf, everyNote, liveChoice, onlyNote, toggledNote } from "./noteChoice";

const A = note({ id: 100, pitch: 59, start: 0, length: 1 });
const B = note({ id: 101, pitch: 57, start: 2, length: 0.25 });
const HIDDEN = note({ id: 102, pitch: 70, start: 0, length: 4 });
const RIFF = clip({ notes: [A, B, HIDDEN] });
const ids = (choice: ReturnType<typeof everyNote>) => [...(choice?.notes ?? [])].toSorted((a, b) => a - b);

test("a note is chosen alone, added and taken out, and an empty choice is none", () => {
  const one = onlyNote(null, 50, 100);
  expect(onlyNote(one, 50, 100)).toBe(one);
  const two = present(toggledNote(one, 50, 101));
  expect(ids(two)).toEqual([100, 101]);
  expect(ids(toggledNote(two, 50, 100))).toEqual([101]);
  expect(toggledNote(one, 50, 100)).toBeNull();
  expect(ids(onlyNote(two, 50, 100))).toEqual([100]);
  expect(ids(everyNote(RIFF))).toEqual([100, 101, 102]);
  expect(everyNote(clip({ notes: [] }))).toBeNull();
  expect(chosenIn(RIFF.notes, two)).toEqual([A, B]);
  expect([chosenText(two), chosenText(null)]).toEqual(["2 個を選択", ""]);
});

test("notes that are gone leave the choice, and those that moved stay in it", () => {
  const two = present(choiceOf(50, [101, 100]));
  expect(liveChoice(two, clip({ notes: [{ ...A, start: 3 }, B] }))).toBe(two);
  const left = present(liveChoice(two, clip({ notes: [B] })));
  expect(ids(left)).toEqual([101]);
  // 戻ってきても、選ばれない。
  expect(liveChoice(left, RIFF)).toBe(left);
  expect(liveChoice(left, clip({ notes: [A] }))).toBeNull();
  expect(liveChoice(two, { ...RIFF, id: 51 })).toBeNull();
});
