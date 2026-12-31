import { expect, test } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import { present } from "../test/present";
import type { Note, NoteTransform } from "../types";
import type { Context } from "./keyPress";
import { choiceOf } from "./noteChoice";
import { transformChosen, transformNotes } from "./transformNotes";

const A = note({ id: 100, start: 0.1 });
const B = note({ id: 101, start: 1.1 });
const having = (...notes: Note[]) => project({ tracks: [track({ clips: [clip({ notes }), null] })] });
const BOTH = present(choiceOf(50, [100, 101]));
const TARGET = { track: 10, clip: 50 };

test("the button changes what is left of the choice when it is sent", () => {
  const send = transformChosen(TARGET, BOTH, "reverse");
  expect(send(having(A, B))).toMatchObject({ notes: [{ id: 100 }, { id: 101 }], how: "reverse" });
  expect(send(having(B))).toBeNull();
  expect(transformChosen(TARGET, BOTH, "halve")(having(B))).toMatchObject({ notes: [{ id: 101 }], how: "halve" });
  expect(transformChosen(TARGET, BOTH, "double")(having())).toBeNull();
  expect(transformChosen(TARGET, BOTH, "double")(project({ tracks: [] }))).toBeNull();
});

const pressed = (how: NoteTransform, focus: Partial<Context["focus"]>) =>
  transformNotes(how)({
    state: { view: view({ project: having(A, B) }), selected: { track: 10, scene: 1 }, lifted: null },
    focus: { area: "roll", field: null, note: null, notes: null, local: [], ...focus },
    key: "r",
  });

test("the key acts on the choice, or on the focused note, or does nothing", () => {
  expect(pressed("reverse", { notes: BOTH })).toHaveLength(1);
  expect(pressed("double", { note: 101 })).toHaveLength(1);
  expect(pressed("double", {})).toEqual([]);
});
