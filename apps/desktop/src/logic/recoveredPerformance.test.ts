import { expect, test } from "vitest";
import { performanceNotes } from "./recoveredPerformance";

test("work without a performance says nothing about one", () => {
  expect(performanceNotes({})).toEqual([]);
});

test("a performance that was laid says how much came back, what is missing, and how to take it away", () => {
  expect(performanceNotes({ performance: { placed: 9, knobs: 3, knobs_left_out: 0 } })).toEqual([
    "録っている途中だった演奏を、曲に並べました (9 個 · つまみ 3 つ)。落ちる直前の数秒は、入っていません。演奏だけを、Undo で取り消せます。",
  ]);
  expect(performanceNotes({ performance: { placed: 1, knobs: 0, knobs_left_out: 2 } })).toEqual([
    "録っている途中だった演奏を、曲に並べました (1 個)。落ちる直前の数秒は、入っていません。演奏だけを、Undo で取り消せます。",
    "つまみ 2 つの動きは、先がもう無いか、曲に入らないので、書いていません。",
  ]);
});

test("a performance that could not be laid says why, and that the edits are there", () => {
  const performance = { placed: 0, knobs: 0, knobs_left_out: 1, problem: "the song is full" };
  expect(performanceNotes({ performance })).toEqual([
    "録っている途中だった演奏は、曲に並べられませんでした (the song is full)。ほかの編集は、戻っています。",
  ]);
});
