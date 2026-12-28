import { expect, test } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import type { Note } from "../types";
import { copiedFrom, createComing, createNoteClipboard, placeOf, spanOf } from "./noteCopies";

const A = note({ id: 100, pitch: 45, start: 1, length: 0.5, velocity: 90 });
const B = note({ id: 101, pitch: 50, start: 2, length: 0.25, velocity: 70 });
const AT = { track: { id: 10 }, scene: { clip: 50 } };
const having = (...notes: Note[]) => project({ tracks: [track({ clips: [clip({ notes }), null] })] });
const answer = (...notes: Note[]) => view({ project: having(...notes) });
const HERE = placeOf({ document: "one" }, 50);
const THERE = placeOf({ document: "one" }, 51);
const startsOf = (notes: readonly { start: number }[] | null) => notes?.map(({ start }) => start) ?? null;

test("the span runs from the first start to the last end, in whole beats", () => {
  expect(spanOf([A, B])).toBe(2);
  expect(spanOf([A])).toBe(1);
  expect(spanOf([{ start: 0, length: 3.75 }])).toBe(4);
  expect(spanOf([{ start: 0, length: 4 }])).toBe(4);
  expect(spanOf([{ start: 0, length: 4.25 }])).toBe(5);
  // 足し算の丸めは、1 拍に数えない。
  expect(spanOf([{ start: 0.1, length: 0.2 + 0.8 + Number.EPSILON }])).toBe(1);
});

test("pasting goes on after what was copied, starts at the same beat elsewhere, and at the old place after a cut", () => {
  const board = createNoteClipboard();
  expect(board.next(HERE)).toBeNull();
  board.take(copiedFrom([A, B]), HERE, false);
  expect(board.next(HERE)).toEqual([
    { pitch: 45, start: 3, length: 0.5, velocity: 90 },
    { pitch: 50, start: 4, length: 0.25, velocity: 70 },
  ]);
  board.pasted(HERE);
  const refused = board.pasted(HERE);
  expect(startsOf(board.next(HERE))).toEqual([7, 8]);
  refused();
  expect(startsOf(board.next(HERE))).toEqual([5, 6]);
  expect(startsOf(board.next(THERE))).toEqual([1, 2]);
  // 同じ ID の、別の文書のクリップ。
  expect(startsOf(board.next(placeOf({ document: "two" }, 50)))).toEqual([1, 2]);
  const cut = copiedFrom([A]);
  board.take(cut, HERE, true);
  // 前に持っていたものの、遅れて届いた断りは、いまのものに効かない。
  refused();
  expect(startsOf(board.next(HERE))).toEqual([1]);
  board.uncut(copiedFrom([A]), HERE);
  expect(startsOf(board.next(HERE))).toEqual([1]);
  board.uncut(cut, HERE);
  expect(startsOf(board.next(HERE))).toEqual([2]);
});

const copying = () => {
  const made = createComing(50);
  made.sent(having(A, B), { type: "notes_copy", ...AT, notes: [{ id: 101 }], beats: 1, pitch: 12 });
  return made;
};
const COPY = { ...B, id: 105, start: 3, pitch: 62 };

test("the new notes are known only when the answer holds what was there and exactly what was asked for", () => {
  const unknown = [
    answer(A, B),
    // CLI の notes-add が、先に・あとに入った。
    answer(A, B, note({ id: 104, pitch: 1 }), COPY),
    answer(A, B, COPY, note({ id: 106, pitch: 1 })),
    answer(A, B, note({ id: 104, pitch: 1 })),
    // 同じ数だけ増えて、もとのノートも変わっている。
    answer({ ...A, start: 0 }, B, COPY),
    answer(A, COPY),
    view({ project: having() }),
    view({ project: project({ tracks: [] }) }),
  ];
  for (const wrong of unknown) {
    const made = copying();
    made.passed(wrong);
    expect(made.notes()).toBe("unknown");
  }
  const made = copying();
  expect(made.notes()).toBe("waiting");
  // 答えを知らされる前でも、続きの依頼を作る中身から分かる。
  expect(made.notes(having(A, B, COPY))).toEqual([105]);
  expect(made.notes(having(A, B))).toBe("unknown");
  made.passed(answer(A, B, COPY));
  expect(made.notes()).toEqual([105]);
  expect(made.notes(having(A, B))).toEqual([105]);
});

test("added notes are known by their values, whatever the last digit became on the way; a refusal made none", () => {
  const asked = { pitch: 60, start: 1 / 3, length: 1 / 3, velocity: 100 };
  const made = createComing(50);
  expect(made.notes(having(A))).toBe("unknown");
  made.sent(having(A), { type: "notes_add", ...AT, notes: [asked] });
  expect(made.notes(having(A, { ...asked, id: 7, start: 1 / 3 + 1e-16 * 2, length: 1 / 3 - 1e-16 }))).toEqual([7]);
  for (const change of [{ pitch: 61 }, { velocity: 99 }, { start: 0.34 }, { length: 0.34 }])
    expect(made.notes(having(A, { ...asked, id: 7, ...change }))).toBe("unknown");
  made.refused();
  expect(made.notes()).toBe("none");
});
