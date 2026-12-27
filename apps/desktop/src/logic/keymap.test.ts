// 登録簿の表そのもの: どのキーが、どの場所で、何になるか。場所ごとに確かめる。
import { expect, test } from "vitest";
import { commandOf, clip, note, project, track, view } from "../test/fixtures";
import type { Press, Area, Field, Focus, KeyState, LocalOp } from "./keyPress";
import { OPERATIONS, resolve } from "./keymap";

const press = (name: string, overrides: Partial<Press> = {}): Press => ({
  key: name,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  isComposing: false,
  repeat: false,
  ...overrides,
});
const cmd = (name: string, overrides: Partial<Press> = {}) => press(name, { metaKey: true, ...overrides });
const held = { repeat: true };
const focus = (
  area: Area = "global",
  field: Field = null,
  local: LocalOp[] = [],
  noteId: number | null = null,
): Focus => ({ area, field, note: noteId, local });

const PROJECT = project({
  tracks: [
    track({ clips: [clip({ notes: [note({ id: 100, pitch: 48, start: 1 })] }), null] }),
    track({ id: 11, name: "Drums" }),
  ],
});
const STATE: KeyState = { view: view({ project: PROJECT }), selected: { track: 10, scene: 1 }, lifted: null };
const at = (pressed: Press, where: Focus = focus(), state = STATE) => resolve(pressed, where, state);
const idOf = (pressed: Press, where: Focus = focus()) => at(pressed, where)?.id ?? null;
const AREAS: Area[] = ["global", "grid", "roll"];
const file = (action: string) => ({ kind: "file", action });
/** その操作が出す `Action` が、いまのプロジェクトに対して送る Command。 */
function commandsOf(resolved: ReturnType<typeof resolve>) {
  const effect = resolved?.effect;
  if (effect?.kind !== "actions") throw new Error("not an action");
  return effect.actions.map((action) => commandOf(action, PROJECT));
}

test("the file keys produce the same FileAction as the buttons", () => {
  expect(at(cmd("n"))?.effect).toEqual(file("new"));
  expect(at(cmd("o"))?.effect).toEqual(file("open"));
  expect(at(cmd("s"))?.effect).toEqual(file("save"));
  expect(at(cmd("S", { shiftKey: true }))?.effect).toEqual(file("save_as"));
  // ⌘W も ⌘Q も、窓を閉じる手順へ行く (赤いボタンと同じ道)。
  expect(at(cmd("w"))?.effect).toEqual(file("close"));
  expect(at(cmd("q"))?.effect).toEqual(file("close"));
});

test("⌘Z and ⇧⌘Z produce undo and redo, in every area", () => {
  for (const area of AREAS) {
    expect(at(cmd("z"), focus(area))?.effect, area).toEqual({ kind: "actions", actions: [{ type: "undo" }] });
    expect(at(cmd("Z", { shiftKey: true }), focus(area))?.effect, area).toEqual({
      kind: "actions",
      actions: [{ type: "redo" }],
    });
  }
});

test("Space sends the one toggle command, wherever the focus is not using it, and does not repeat", () => {
  const toggle = { kind: "actions", actions: [{ type: "transport_toggle" }] };
  for (const area of AREAS) {
    expect(at(press(" "), focus(area))?.effect, area).toEqual(toggle);
    expect(at(press(" ", { repeat: true }), focus(area)), area).toEqual({ id: "play_stop", effect: null });
  }
  expect(at(press(" "), focus("dialog"))).toBeNull();
});

test("Delete and the arrows mean the clip and the selection in the session, the note in the piano roll", () => {
  for (const name of ["Backspace", "Delete"]) {
    expect(at(press(name), focus("grid"))?.effect, name).toEqual({
      kind: "actions",
      actions: [{ type: "clip_clear", track: { id: 10 }, scene: { clip: 50 } }],
    });
    expect(at(press(name), focus("roll", "button", [], 100))?.effect, name).toEqual({
      kind: "actions",
      actions: [{ type: "note_remove", track: { id: 10 }, scene: { clip: 50 }, note: { id: 100 } }],
    });
    // どちらの場所でもなければ、何も消さない。
    expect(at(press(name)), name).toBeNull();
  }
  expect(at(press("ArrowRight"), focus("grid"))?.effect).toEqual({
    kind: "ui",
    op: { type: "select", slot: { track: 11, scene: 1 } },
  });
  expect(commandsOf(at(press("ArrowRight"), focus("roll", "button", [], 100)))).toMatchObject([
    { type: "note_move", start: 1.25, pitch: 48 },
  ]);
  expect(at(press("ArrowRight"))).toBeNull();
});

test("in a text field no printable key, Space, Delete, arrow or ⌘Z triggers anything, in any area", () => {
  const typed = [
    press("a"),
    press("z"),
    press("/"),
    press(","),
    press(" "),
    press("Backspace"),
    press("Delete"),
    press("ArrowLeft"),
    press("ArrowRight"),
    press("ArrowUp"),
    press("ArrowDown"),
    cmd("z"),
    cmd("Z", { shiftKey: true }),
    cmd("a"),
  ];
  for (const area of AREAS) {
    for (const field of ["text", "select"] satisfies Field[]) {
      for (const pressed of typed) {
        expect(idOf(pressed, focus(area, field, [], 100)), `${area} ${field} ${pressed.key}`).toBeNull();
      }
    }
  }
  // 欄の編集に使わない ⌘ つきのキーは、入力欄の中でも効く。
  expect(idOf(cmd("s"), focus("grid", "text"))).toBe("save");
  expect(idOf(cmd("w"), focus("global", "text"))).toBe("close");
});

test("a key pressed while composing text (IME) triggers nothing, even Enter and Escape in a name field", () => {
  const name = focus("grid", "text", ["commit", "cancel"]);
  for (const composing of [{ isComposing: true }, { keyCode: 229 }]) {
    expect(at(press("Enter", composing), name)).toBeNull();
    expect(at(press("Escape", composing), name)).toBeNull();
    expect(at(press(" ", composing))).toBeNull();
    expect(at(cmd("s", composing))).toBeNull();
    expect(at(cmd("z", composing))).toBeNull();
  }
  expect(at(press("Enter"), name)?.effect).toEqual({ kind: "ui", op: { type: "local", op: "commit" } });
  expect(at(press("Escape"), name)?.effect).toEqual({ kind: "ui", op: { type: "local", op: "cancel" } });
});

test("Enter and F2 on a track name start renaming; Enter on any other button presses it", () => {
  const name = focus("grid", "button", ["edit"]);
  expect(at(press("Enter"), name)?.effect).toEqual({ kind: "ui", op: { type: "local", op: "edit" } });
  expect(at(press("F2"), name)?.effect).toEqual({ kind: "ui", op: { type: "local", op: "edit" } });
  expect(at(press("Enter"), focus("grid", "button"))).toBeNull();
  expect(at(press(" "), focus("grid", "button"))).toBeNull();
  expect(at(press("F2"), focus("grid", "button"))).toEqual({ id: "rename", effect: null });
});

test("Escape cancels whatever the focused part offers to cancel", () => {
  expect(at(press("Escape"), focus("grid", "button", ["cancel"]))?.effect).toEqual({
    kind: "ui",
    op: { type: "local", op: "cancel" },
  });
  expect(at(press("Escape"))).toEqual({ id: "cancel", effect: null });
});

test("⌘, and ⌘/ open the panels", () => {
  expect(at(cmd(","))?.effect).toEqual({ kind: "ui", op: { type: "preferences" } });
  expect(at(cmd("/"))?.effect).toEqual({ kind: "ui", op: { type: "shortcuts" } });
});

test("while a dialog is up only its own keys work: Tab cycles, Escape cancels, nothing reaches the document", () => {
  const dialog = focus("dialog", "button", ["cancel"]);
  expect(at(press("Tab"), dialog)?.effect).toEqual({ kind: "ui", op: { type: "focus", step: 1 } });
  expect(at(press("Tab", { shiftKey: true }), dialog)?.effect).toEqual({ kind: "ui", op: { type: "focus", step: -1 } });
  expect(at(press("Escape"), dialog)?.effect).toEqual({ kind: "ui", op: { type: "local", op: "cancel" } });
  // ボタンを押すキーは、ボタンのもの。
  expect(at(press("Enter"), dialog)).toBeNull();
  expect(at(press(" "), dialog)).toBeNull();
  const behind = [cmd("z"), cmd("s"), cmd("n"), cmd("o"), cmd("w"), cmd("q"), cmd(","), cmd("/"), press("Backspace")];
  for (const pressed of [...behind, press(" "), press("ArrowLeft"), press("F2")]) {
    expect(at(pressed, focus("dialog")), pressed.key).toBeNull();
  }
});

test("a held key repeats undo, redo, nudges and selection moves, and nothing else", () => {
  expect(at(cmd("z", held))?.effect).not.toBeNull();
  expect(at(cmd("Z", { shiftKey: true, ...held }))?.effect).not.toBeNull();
  expect(at(press("ArrowRight", held), focus("grid"))?.effect).not.toBeNull();
  expect(at(press("ArrowRight", held), focus("roll", "button", [], 100))?.effect).not.toBeNull();
  for (const pressed of [cmd("s"), cmd("n"), cmd("o"), cmd("w"), cmd(","), cmd("/"), press("Escape")]) {
    expect(at({ ...pressed, ...held }), pressed.key).toMatchObject({ effect: null });
  }
  expect(at(press("Delete", held), focus("grid"))).toEqual({ id: "clip_delete", effect: null });
  expect(at(press("Delete", held), focus("roll", "button", [], 100))).toEqual({ id: "note_delete", effect: null });
});

test("in a dialog a held Enter or Space does not press the button; outside, the button keeps it", () => {
  for (const name of ["Enter", " "]) {
    expect(at(press(name, held), focus("dialog", "button")), name).toMatchObject({ effect: null });
    expect(at(press(name), focus("dialog", "button")), name).toBeNull();
    expect(at(press(name, held), focus("grid", "button")), name).toBeNull();
    // スクロールする表の上の Space は、表のもの。
    expect(at(press(name, held), focus("dialog")), name).toBeNull();
  }
});

test("every operation that repeats is relative or local, never a file action", () => {
  const repeating = OPERATIONS.filter((operation) => operation.repeat).map((operation) => operation.id);
  expect(repeating).toEqual([
    "undo",
    "redo",
    "slot_select",
    "note_nudge",
    "envelope_step",
    "envelope_step_fine",
    "envelope_next",
    "envelope_previous",
    "envelope_extend",
    "envelope_extend_back",
    "warp_marker_step",
    "warp_marker_step_fine",
    "warp_marker_hop",
    "warp_marker_next",
    "warp_marker_previous",
    "lfo_step",
    "lfo_step_fine",
    "param_step",
    "param_step_fine",
    "device_shift",
    "focus_next",
    "focus_previous",
  ]);
});
