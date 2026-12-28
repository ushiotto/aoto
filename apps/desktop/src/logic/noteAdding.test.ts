import { expect, test } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import type { Note } from "../types";
import type { ScreenCommand } from "./action";
import { addingNotes, type Chooser } from "./noteAdding";
import { choiceOf, type NoteChoice } from "./noteChoice";

const A = note({ id: 100, start: 0 });
const having = (...notes: Note[]) => project({ tracks: [track({ clips: [clip({ notes }), null] })] });
const COPY: ScreenCommand = {
  type: "notes_copy",
  track: { id: 10 },
  scene: { clip: 50 },
  notes: [{ id: 100 }],
  beats: 1,
  pitch: 0,
};

function asked() {
  const seen: { choice: NoteChoice | null; focus: string[] } = { choice: choiceOf(50, [100]), focus: [] };
  const choose: Chooser["choose"] = (next, focus) => {
    seen.choice = next(seen.choice);
    seen.focus.push(focus);
  };
  const action = addingNotes({ notes: seen.choice, choose }, 50, COPY);
  action.asked?.();
  action.sent?.(having(A), COPY);
  return { seen, action };
}

test("the added notes are chosen when the answer comes, and only the press moves the focus", () => {
  const { seen, action } = asked();
  expect(seen.choice?.coming).toBeDefined();
  action.passed?.(view({ project: having(A, { ...A, id: 101, start: 1 }) }));
  expect(seen.choice).toEqual(choiceOf(50, [101]));
  expect(seen.focus).toEqual(["roll", "stay"]);
});

test("a refusal brings the old choice back", () => {
  const { seen, action } = asked();
  action.refused?.(true);
  expect(seen.choice).toEqual(choiceOf(50, [100]));
});
