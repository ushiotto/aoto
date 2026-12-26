import { expect, test } from "vitest";
import { bus, commandOf, clip, note, project, track, view } from "../test/fixtures";
import type { Project } from "../types";
import {
  createSelected,
  deleteClip,
  deleteNote,
  duplicateSelected,
  liftSelected,
  moveSelection,
  nudgeNote,
  pasteLifted,
} from "./keyActions";
import type { Context, Focus } from "./keyPress";
import type { Slot } from "./slots";

const RIFF: Slot = { track: 10, scene: 1 };
const withNote = (overrides = {}): Project =>
  project({
    tracks: [
      track({ clips: [clip({ notes: [note({ id: 100, pitch: 48, start: 1, ...overrides })] }), null] }),
      track({ id: 11, name: "Drums" }),
    ],
  });
const focus = (overrides: Partial<Focus> = {}): Focus => ({
  area: "global",
  field: null,
  note: null,
  local: [],
  ...overrides,
});
const context = (overrides: Partial<Context["state"]> = {}, key = "Delete", at = focus()): Context => ({
  state: { view: view(), selected: null, lifted: null, ...overrides },
  focus: at,
  key,
});

/** 操作が 1 つだけ出ていること。 */
function only<T>(actions: readonly T[]): T {
  const [action] = actions;
  if (action === undefined || actions.length !== 1) throw new Error(`expected one action, got ${actions.length}`);
  return action;
}

test("Delete in the session clears the clip of the selected slot, by id", () => {
  expect(deleteClip(context({ selected: RIFF }))).toEqual([
    { type: "clip_clear", track: { id: 10 }, scene: { clip: 50 } },
  ]);
  // 空のスロット、選んでいない。
  expect(deleteClip(context({ selected: { track: 10, scene: 2 } }))).toEqual([]);
  expect(deleteClip(context())).toEqual([]);
});

const EMPTY: Slot = { track: 10, scene: 2 };
const lifted = (way: "move" | "copy") => ({ way, clip: 50, from: RIFF });

test("cut and copy pick up the clip of the selected slot, and nothing from an empty one", () => {
  expect(liftSelected("move")(context({ selected: RIFF }))).toEqual({ type: "lift", lifted: lifted("move") });
  expect(liftSelected("copy")(context({ selected: RIFF }))).toEqual({ type: "lift", lifted: lifted("copy") });
  expect(liftSelected("copy")(context({ selected: EMPTY }))).toBeNull();
  expect(liftSelected("move")(context())).toBeNull();
});

test("paste puts what was picked up into the selected slot, by id", () => {
  const to = { to_track: { id: 10 }, to_scene: { id: 2 } };
  const refs = { track: { id: 10 }, scene: { clip: 50 }, ...to };
  expect(pasteLifted(context({ selected: EMPTY, lifted: lifted("move") }))).toEqual([{ type: "clip_move", ...refs }]);
  expect(pasteLifted(context({ selected: EMPTY, lifted: lifted("copy") }))).toEqual([{ type: "clip_copy", ...refs }]);
  // 切り取ったクリップを、もとのスロットに。持っていない。選んでいない。
  expect(pasteLifted(context({ selected: RIFF, lifted: lifted("move") }))).toEqual([]);
  expect(pasteLifted(context({ selected: EMPTY }))).toEqual([]);
  expect(pasteLifted(context({ lifted: lifted("copy") }))).toEqual([]);
});

test("duplicate names the clip, also when it was moved to another track before the request goes", () => {
  const duplicate = only(duplicateSelected(context({ selected: RIFF })));
  const command = { type: "clip_duplicate", track: { id: 10 }, scene: { clip: 50 } };
  expect(commandOf(duplicate, project())).toEqual(command);
  const moved = project({ tracks: [track({ clips: [null, null] }), track({ id: 11, clips: [null, clip()] })] });
  expect(commandOf(duplicate, moved)).toEqual({ ...command, track: { id: 11 } });
  expect(commandOf(duplicate, project({ tracks: [track({ clips: [null, null] })] }))).toBeNull();
  expect(duplicateSelected(context({ selected: EMPTY }))).toEqual([]);
});

test("the create key makes a clip in the selected empty slot, and nothing anywhere else", () => {
  const empty = only(createSelected(context({ selected: { track: 10, scene: 2 } })));
  expect(commandOf(empty, project())).toEqual({
    type: "clip_set",
    track: { id: 10 },
    scene: { id: 2 },
    name: "Clip 2",
  });
  expect(commandOf(only(createSelected(context({ selected: RIFF }))), project())).toBeNull();
  expect(createSelected(context())).toEqual([]);
});

test("the arrows step over returns and groups, which have no slots", () => {
  const tracks = [track(), bus("return"), track({ id: 11, name: "Drums" }), bus("group", { id: 21 })];
  const state = { view: view({ project: project({ tracks }) }), selected: RIFF };
  expect(moveSelection(context(state, "ArrowRight"))).toEqual({ type: "select", slot: { track: 11, scene: 1 } });
  const last = { ...state, selected: { track: 11, scene: 1 } };
  expect(moveSelection(context(last, "ArrowRight"))).toBeNull();
});

test("Delete in the piano roll removes the focused note of the open clip", () => {
  const state = { view: view({ project: withNote() }), selected: RIFF };
  expect(deleteNote(context(state, "Delete", focus({ area: "roll", note: 100 })))).toEqual([
    { type: "note_remove", track: { id: 10 }, scene: { clip: 50 }, note: { id: 100 } },
  ]);
  expect(deleteNote(context(state, "Delete", focus({ area: "roll" })))).toEqual([]);
  expect(deleteNote(context(state, "Delete", focus({ area: "roll", note: 999 })))).toEqual([]);
});

test("an arrow nudges the focused note by a sixteenth or a semitone, from where the note is when it is sent", () => {
  const state = { view: view({ project: withNote() }), selected: RIFF };
  const at = focus({ area: "roll", note: 100 });
  const right = only(nudgeNote(context(state, "ArrowRight", at)));
  const up = only(nudgeNote(context(state, "ArrowUp", at)));
  const moved = { type: "note_move", track: { id: 10 }, scene: { clip: 50 }, note: { id: 100 } };
  expect(commandOf(right, withNote())).toEqual({ ...moved, pitch: 48, start: 1.25 });
  expect(commandOf(up, withNote())).toEqual({ ...moved, pitch: 49, start: 1 });
  // 押しっぱなし: 前の 1 つが通ったあとの位置から、もう 1 つ進む (同じ値を 2 度送らない)。
  expect(commandOf(right, withNote({ start: 1.25 }))).toEqual({ ...moved, pitch: 48, start: 1.5 });
  const left = only(nudgeNote(context(state, "ArrowLeft", at)));
  const down = only(nudgeNote(context(state, "ArrowDown", at)));
  expect(commandOf(left, withNote())).toEqual({ ...moved, pitch: 48, start: 0.75 });
  expect(commandOf(down, withNote())).toEqual({ ...moved, pitch: 47, start: 1 });
});

test("a nudge never leaves the clip or the pitch range, and sends nothing once the note is gone", () => {
  const state = { view: view({ project: withNote() }), selected: RIFF };
  const at = focus({ area: "roll", note: 100 });
  const nudge = (key: string) => only(nudgeNote(context(state, key, at)));
  expect(commandOf(nudge("ArrowLeft"), withNote({ start: 0 }))).toBeNull();
  expect(commandOf(nudge("ArrowRight"), withNote({ start: 3.75 }))).toBeNull();
  expect(commandOf(nudge("ArrowUp"), withNote({ pitch: 127 }))).toBeNull();
  expect(commandOf(nudge("ArrowDown"), withNote({ pitch: 0 }))).toBeNull();
  expect(commandOf(nudge("ArrowRight"), project())).toBeNull();
  // フォーカスがノートに無ければ、何も出さない。
  expect(nudgeNote(context(state, "ArrowRight", focus({ area: "roll" })))).toEqual([]);
  expect(nudgeNote(context(state, "a", at))).toEqual([]);
});

test("an arrow in the session moves the selection to the neighbouring slot and stops at the edges", () => {
  const move = (selected: Slot | null, key: string) => moveSelection(context({ selected }, key));
  expect(move(null, "ArrowDown")).toEqual({ type: "select", slot: { track: 10, scene: 1 } });
  expect(move(RIFF, "ArrowRight")).toEqual({ type: "select", slot: { track: 11, scene: 1 } });
  expect(move(RIFF, "ArrowDown")).toEqual({ type: "select", slot: { track: 10, scene: 2 } });
  expect(move({ track: 11, scene: 2 }, "ArrowLeft")).toEqual({ type: "select", slot: { track: 10, scene: 2 } });
  expect(move({ track: 11, scene: 2 }, "ArrowUp")).toEqual({ type: "select", slot: { track: 11, scene: 1 } });
  expect(move(RIFF, "ArrowLeft")).toBeNull();
  expect(move(RIFF, "ArrowUp")).toBeNull();
  expect(move({ track: 11, scene: 2 }, "ArrowRight")).toBeNull();
  // 選んでいたスロットが、もう無い: 左上から。
  expect(move({ track: 99, scene: 1 }, "ArrowRight")).toEqual({ type: "select", slot: { track: 10, scene: 1 } });
  expect(moveSelection(context({ view: view({ project: project({ tracks: [] }) }) }, "ArrowDown"))).toBeNull();
});
