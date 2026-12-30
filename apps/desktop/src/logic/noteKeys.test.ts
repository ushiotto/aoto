import { expect, test } from "vitest";
import { commandOf, clip, note, project, track, view } from "../test/fixtures";
import type { Note, Project } from "../types";
import { type Action, withinOf } from "./action";
import type { Context, UiOp } from "./keyPress";
import { choiceOf, type NoteChoice } from "./noteChoice";
import { createNoteClipboard } from "./noteCopies";
import { copyNotes, cutNotes, deleteNotes, duplicateNotes, louderNotes, nudgeNotes, pasteNotes } from "./noteKeys";

const LOW = note({ id: 100, pitch: 48, start: 1 });
const HIGH = note({ id: 101, pitch: 60, start: 2 });
const OTHER = note({ id: 102, pitch: 52, start: 0 });
const AT = { track: { id: 10 }, scene: { clip: 50 } };
const having = (...notes: Note[]): Project => project({ tracks: [track({ clips: [clip({ notes }), null] })] });
const ALL = having(LOW, HIGH, OTHER);
const BOTH = choiceOf(50, [101, 100]);

const context = (key: string, on: number | null, notes: NoteChoice | null = null, now = ALL): Context => ({
  state: { view: view({ project: now }), selected: { track: 10, scene: 1 }, lifted: null },
  focus: { area: "roll", field: null, note: on, notes, local: [] },
  key,
});
/** 1 つだけ出た操作。 */
function only(actions: readonly Action[]): Action {
  const [action] = actions;
  if (action === undefined || actions.length !== 1) throw new Error(`expected one action, got ${actions.length}`);
  return action;
}

test("Delete removes the chosen notes in one command, or the focused one that is not chosen", () => {
  expect(commandOf(only(deleteNotes(context("Delete", 101, BOTH))), ALL)).toEqual({
    type: "notes_remove",
    ...AT,
    notes: [{ id: 100 }, { id: 101 }],
  });
  const one = { type: "note_remove", ...AT, note: { id: 102 } };
  expect(commandOf(only(deleteNotes(context("Delete", 102, BOTH))), ALL)).toEqual(one);
  expect(commandOf(only(deleteNotes(context("Delete", 102))), ALL)).toEqual(one);
  // 送るときまでに 1 つ消えていたら、残ったものだけ。
  expect(commandOf(only(deleteNotes(context("Delete", null, BOTH))), having(HIGH, OTHER))).toEqual({
    ...one,
    note: { id: 101 },
  });
  for (const nothing of [context("Delete", null), context("Delete", 999), context("Delete", null, choiceOf(51, [100]))])
    expect(deleteNotes(nothing)).toEqual([]);
});

const send = (key: string, octave: boolean, on: number | null, notes: NoteChoice | null, now = ALL) =>
  commandOf(only(nudgeNotes(octave)(context(key, on, notes))), now);

test("an arrow nudges by a sixteenth or a semitone, and by an octave with Shift, from where the notes are when it is sent", () => {
  const several = { type: "notes_move", ...AT, notes: [{ id: 100 }, { id: 101 }] };
  expect(send("ArrowRight", false, null, BOTH)).toEqual({ ...several, beats: 0.25, pitch: 0 });
  expect(send("ArrowLeft", false, 100, BOTH)).toEqual({ ...several, beats: -0.25, pitch: 0 });
  expect(send("ArrowUp", true, 100, BOTH)).toEqual({ ...several, beats: 0, pitch: 12 });
  expect(send("ArrowDown", true, 100, BOTH)).toEqual({ ...several, beats: 0, pitch: -12 });
  // 1 つなら、送るときの場所からの行き先。
  const moved = having({ ...LOW, start: 1.5, pitch: 50 });
  expect(send("ArrowRight", false, 100, null, moved)).toEqual({
    type: "note_move",
    ...AT,
    note: { id: 100 },
    pitch: 50,
    start: 1.75,
  });
  expect(send("ArrowDown", false, 100, null, moved)).toMatchObject({ pitch: 49, start: 1.5 });
});

const pushed = (key: string, octave: boolean, notes: Note[]) => send(key, octave, null, BOTH, having(...notes));

test("a nudge that would take any of the notes out of the clip or the pitches moves none", () => {
  expect(pushed("ArrowLeft", false, [LOW, { ...HIGH, start: 0 }])).toBeNull();
  expect(pushed("ArrowRight", false, [LOW, { ...HIGH, start: 3.75 }])).toBeNull();
  expect(pushed("ArrowUp", false, [LOW, { ...HIGH, pitch: 127 }])).toBeNull();
  expect(pushed("ArrowDown", false, [{ ...LOW, pitch: 0 }, HIGH])).toBeNull();
  expect(pushed("ArrowUp", true, [LOW, { ...HIGH, pitch: 116 }])).toBeNull();
  expect(pushed("ArrowUp", true, [LOW, { ...HIGH, pitch: 115 }])).toMatchObject({ pitch: 12 });
  expect(pushed("ArrowRight", false, [OTHER])).toBeNull();
  expect(nudgeNotes(false)(context("a", 100))).toEqual([]);
});

const within = (notes: NoteChoice | null, on: number | null) =>
  withinOf(only(nudgeNotes(false)(context("ArrowUp", on, notes)))) ?? null;

test("steps of one choice go together, and those of another choice do not", () => {
  expect(within(BOTH, 100)).toBe(BOTH);
  expect(within(BOTH, null)).toBe(BOTH);
  expect(within(BOTH, 102)).toBeNull();
});

/** 写す操作を、行う。 */
function carryOut(op: UiOp | null) {
  if (op?.type !== "copy") throw new Error("expected a copy");
  op.copy();
}

test("with nothing chosen, nothing copied or no clip, the keys of copying do nothing", () => {
  const clipboard = createNoteClipboard();
  const at = (now: Context): Context => ({ ...now, state: { ...now.state, clipboard } });
  const idle = at(context("x", null));
  expect([copyNotes(idle), cutNotes(idle), duplicateNotes(idle), pasteNotes(idle)]).toEqual([null, [], [], []]);
  const chosen = at(context("c", null, BOTH));
  const op = copyNotes(chosen);
  // 押しただけの試しでは、まだ持たない。
  expect(pasteNotes(idle)).toEqual([]);
  carryOut(op);
  expect(commandOf(only(pasteNotes(idle)), ALL)).toMatchObject({
    type: "notes_add",
    notes: [{ start: 3 }, { start: 4 }],
  });
  const closed: Context = { ...idle, state: { ...idle.state, selected: { track: 10, scene: 2 } } };
  expect(pasteNotes(closed)).toEqual([]);
  const unread: Context = { ...idle, state: { ...idle.state, view: null } };
  expect([copyNotes(unread), cutNotes(unread), duplicateNotes(unread), pasteNotes(unread)]).toEqual([null, [], [], []]);
});

test("↑↓ in the strengths change the chosen notes by the same amount, and stop at the end of the range together", () => {
  const press = (key: string, size: number, on: number | null, notes: NoteChoice | null, now = ALL) =>
    commandOf(only(louderNotes(size)(context(key, on, notes))), now);
  const several = { type: "notes_velocity", ...AT, notes: [{ id: 100 }, { id: 101 }] };
  const loud = having({ ...LOW, velocity: 120 }, { ...HIGH, velocity: 60 }, OTHER);
  expect(press("ArrowUp", 1, 100, BOTH, loud)).toEqual({ ...several, by: 1 });
  expect(press("ArrowDown", 10, 100, BOTH, loud)).toEqual({ ...several, by: -10 });
  expect(press("ArrowUp", 10, 101, BOTH, loud)).toEqual({ ...several, by: 7 });
  expect(press("ArrowUp", 1, 100, BOTH, having({ ...LOW, velocity: 127 }, HIGH))).toBeNull();
  // 選んでいない棒なら、それ 1 つ。送るときの強さから。
  const single = { type: "note_set_velocity", ...AT, note: { id: 100 } };
  expect(press("ArrowUp", 10, 100, null, loud)).toEqual({ ...single, velocity: 127 });
  expect(press("ArrowDown", 1, 100, null, loud)).toEqual({ ...single, velocity: 119 });
  expect(louderNotes(1)(context("ArrowLeft", 100))).toEqual([]);
});
