import { expect, test } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import { present } from "../test/present";
import type { Note } from "../types";
import {
  actingOn,
  asMarked,
  awaiting,
  chosenIn,
  chosenText,
  choiceOf,
  everyNote,
  liveChoice,
  onlyNote,
  settledChoice,
  toggledNote,
} from "./noteChoice";
import { createComing } from "./noteCopies";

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

const holding = (...notes: Note[]) => project({ tracks: [track({ clips: [clip({ notes }), null] })] });
const COPY = { ...A, id: 103, start: 1 };
/** A と B を選んで、A の写しを頼んだところ。 */
const waiting = () => {
  const before = choiceOf(50, [100, 101]);
  const made = createComing(50);
  made.sent(holding(A, B), {
    type: "notes_copy",
    track: { id: 10 },
    scene: { clip: 50 },
    notes: [{ id: 100 }],
    beats: 1,
    pitch: 0,
  });
  return { before, made, choice: awaiting(before, 50, made) };
};

test("while copies are awaited the old notes are marked, and only what is made from the answer's content acts on the copies", () => {
  const { made, choice } = waiting();
  expect(ids(choice)).toEqual([100, 101]);
  expect(actingOn(choice)).toBeNull();
  expect(actingOn(choice, holding(A, B))).toBeNull();
  expect(ids(actingOn(choice, holding(A, B, COPY)))).toEqual([103]);
  expect(settledChoice(choice)).toBe(choice);
  expect(ids(asMarked(choice))).toEqual([100, 101]);
  expect(asMarked(choice)?.coming).toBeUndefined();
  // 印の付いているノートを押したら、もう待たない。
  const one = awaiting(choiceOf(50, [100]), 50, made);
  expect(onlyNote(one, 50, 100).coming).toBeUndefined();
  // 別のクリップの選択からは、印を持ってこない。
  expect(ids(awaiting(choiceOf(51, [100]), 50, made))).toEqual([]);
  expect(chosenText(awaiting(null, 50, made))).toBe("");
});

test("the answer chooses the copies, a refusal the old notes, and an uncertain answer none", () => {
  const passed = waiting();
  passed.made.passed(view({ project: holding(A, B, COPY) }));
  expect(ids(settledChoice(passed.choice))).toEqual([103]);
  const refused = waiting();
  refused.made.refused();
  expect(settledChoice(refused.choice)).toBe(refused.before);
  expect(actingOn(refused.choice)).toBe(refused.before);
  const uncertain = waiting();
  uncertain.made.passed(view({ project: holding(A, B, HIDDEN, COPY) }));
  expect(settledChoice(uncertain.choice)).toBeNull();
  // 2 つめだけが通らなければ、1 つめの答えを待つところに戻る。
  const first = waiting();
  const second = createComing(50);
  const both = awaiting(first.choice, 50, second);
  second.refused();
  expect(settledChoice(both)).toBe(first.choice);
});

test("notes that go away while copies are awaited lose their mark, now and if the copy is refused", () => {
  const { made, choice } = waiting();
  expect(liveChoice(choice, clip({ notes: [A, B] }))).toBe(choice);
  const left = present(liveChoice(choice, clip({ notes: [B] })));
  expect(ids(left)).toEqual([101]);
  const none = present(liveChoice(left, clip({ notes: [] })));
  expect(ids(none)).toEqual([]);
  expect(liveChoice(none, { ...RIFF, id: 51 })).toBeNull();
  made.refused();
  expect(ids(settledChoice(left))).toEqual([101]);
  expect(settledChoice(none)).toBeNull();
});
