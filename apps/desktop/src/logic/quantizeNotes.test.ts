import { expect, test } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import { present } from "../test/present";
import type { Note } from "../types";
import type { Context } from "./keyPress";
import { choiceOf } from "./noteChoice";
import { QUANTIZING } from "./quantize";
import { quantizeChosen, quantizeNotes } from "./quantizeNotes";

const A = note({ id: 100, start: 0.1 });
const B = note({ id: 101, start: 1.1 });
const having = (...notes: Note[]) => project({ tracks: [track({ clips: [clip({ notes }), null] })] });
const BOTH = present(choiceOf(50, [100, 101]));
const TARGET = { track: 10, clip: 50 };

test("the button quantises what is left of the choice when it is sent", () => {
  const send = quantizeChosen(TARGET, BOTH, { ...QUANTIZING, grid: "1/4" });
  expect(send(having(A, B))).toMatchObject({ notes: [{ id: 100 }, { id: 101 }], grid: "1/4" });
  expect(send(having(B))).toMatchObject({ notes: [{ id: 101 }] });
  expect(send(having())).toBeNull();
  expect(send(project({ tracks: [] }))).toBeNull();
});

const context = (focus: Partial<Context["focus"]>): Context => ({
  state: { view: view({ project: having(A, B) }), selected: { track: 10, scene: 1 }, lifted: null },
  focus: { area: "roll", field: null, note: null, notes: null, local: [], ...focus },
  key: "u",
});

test("the key acts on the choice or the focused note, and only where there are values", () => {
  expect(quantizeNotes(context({ notes: BOTH, quantizing: QUANTIZING }))).toHaveLength(1);
  expect(quantizeNotes(context({ note: 101, quantizing: QUANTIZING }))).toHaveLength(1);
  expect(quantizeNotes(context({ quantizing: QUANTIZING }))).toEqual([]);
  expect(quantizeNotes(context({ notes: BOTH }))).toEqual([]);
});
