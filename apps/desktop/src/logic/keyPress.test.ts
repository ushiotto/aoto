import { expect, test } from "vitest";
import { cmd, fieldKeeps, key, resolveIn, type Focus, type Operation, type Press } from "./keyPress";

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
const focus = (overrides: Partial<Focus> = {}): Focus => ({
  area: "global",
  field: null,
  note: null,
  local: [],
  ...overrides,
});
const STATE = { view: null, selected: null, lifted: null };

const op = (id: string, overrides: Partial<Operation>): Operation => ({
  id,
  label: id,
  chords: [],
  areas: ["global"],
  repeat: false,
  produces: { kind: "ui", reason: "テスト用の操作", build: () => ({ type: "preferences" }) },
  ...overrides,
});
const TABLE = [
  op("everywhere", { chords: [cmd("k")], typing: true }),
  op("not_while_typing", { chords: [cmd("d")] }),
  op("grid_only", { chords: [key("x")], areas: ["grid"] }),
  op("roll_only", { chords: [key("x")], areas: ["roll"] }),
  op("dialog_only", { chords: [key("Tab")], areas: ["dialog"] }),
  op("repeats", { chords: [key("r")], repeat: true }),
  op("nothing_now", { chords: [key("n")], produces: { kind: "ui", reason: "テスト用の操作", build: () => null } }),
];
const idOf = (pressed: Press, at: Focus) => resolveIn(TABLE, pressed, at, STATE)?.id ?? null;

test("no operation uses Ctrl, or Option with a letter, so a press with either is nobody's", () => {
  expect(idOf(press("k", { metaKey: true, ctrlKey: true }), focus())).toBeNull();
  expect(idOf(press("k", { metaKey: true, altKey: true }), focus())).toBeNull();
});

test("a key pressed while composing text never resolves, however the browser reports it", () => {
  expect(idOf(press("k", { metaKey: true, isComposing: true }), focus())).toBeNull();
  expect(idOf(press("k", { metaKey: true, keyCode: 229 }), focus())).toBeNull();
  expect(idOf(press("k", { metaKey: true }), focus())).toBe("everywhere");
});

test("a text field keeps the keys it types and edits with, and passes the rest on", () => {
  const text = focus({ field: "text" });
  expect(fieldKeeps({ key: "ArrowLeft", alt: true }, text)).toBe(true);
  for (const typed of ["a", "/", " ", "Backspace", "Delete", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"]) {
    expect(fieldKeeps({ key: typed }, text), typed).toBe(true);
  }
  for (const edit of ["z", "a", "c", "v", "x", "ArrowLeft", "Backspace"]) {
    expect(fieldKeeps({ key: edit, meta: true }, text), `⌘${edit}`).toBe(true);
  }
  expect(fieldKeeps({ key: "z", meta: true, shift: true }, text)).toBe(true);
  for (const passed of ["s", "o", "n", "w", "q", ",", "/"]) {
    expect(fieldKeeps({ key: passed, meta: true }, text), `⌘${passed}`).toBe(false);
  }
  expect(fieldKeeps({ key: "Escape" }, text)).toBe(false);
  expect(fieldKeeps({ key: "Enter" }, text)).toBe(false);
  expect(fieldKeeps({ key: "Tab" }, text)).toBe(false);
});

test("a select keeps Enter as well; a button keeps only the keys that press it", () => {
  const select = focus({ field: "select" });
  expect(fieldKeeps({ key: "Enter" }, select)).toBe(true);
  expect(fieldKeeps({ key: "ArrowDown" }, select)).toBe(true);
  expect(fieldKeeps({ key: " " }, select)).toBe(true);
  expect(fieldKeeps({ key: "Escape" }, select)).toBe(false);

  const button = focus({ field: "button" });
  expect(fieldKeeps({ key: " " }, button)).toBe(true);
  expect(fieldKeeps({ key: "Enter" }, button)).toBe(true);
  expect(fieldKeeps({ key: "Backspace" }, button)).toBe(false);
  expect(fieldKeeps({ key: "ArrowLeft" }, button)).toBe(false);
  expect(fieldKeeps({ key: "z", meta: true }, button)).toBe(false);
  // その上で Enter が別の操作を始める部品 (トラック名) では、Enter を渡す。Space は、押すまま。
  const name = focus({ field: "button", local: ["edit"] });
  expect(fieldKeeps({ key: "Enter" }, name)).toBe(false);
  expect(fieldKeeps({ key: " " }, name)).toBe(true);
  // Space を渡すと宣言したボタン (ノート) は、Enter で押す。
  const played = { ...button, plays: true };
  expect(fieldKeeps({ key: " " }, played)).toBe(false);
  expect(fieldKeeps({ key: "Enter" }, played)).toBe(true);
});

test("outside a field nothing is kept", () => {
  expect(fieldKeeps({ key: " " }, focus())).toBe(false);
  expect(fieldKeeps({ key: "z", meta: true }, focus())).toBe(false);
});

test("an operation resolves only where it applies; a global one applies everywhere but in a dialog", () => {
  expect(idOf(press("x"), focus({ area: "grid" }))).toBe("grid_only");
  expect(idOf(press("x"), focus({ area: "roll" }))).toBe("roll_only");
  expect(idOf(press("x"), focus())).toBeNull();
  expect(idOf(press("k", { metaKey: true }), focus({ area: "grid" }))).toBe("everywhere");
  expect(idOf(press("k", { metaKey: true }), focus({ area: "dialog" }))).toBeNull();
  expect(idOf(press("Tab"), focus({ area: "dialog" }))).toBe("dialog_only");
  expect(idOf(press("Tab"), focus())).toBeNull();
});

test("a key the focused field keeps resolves to nothing, in every area", () => {
  for (const area of ["global", "grid", "roll"] as const) {
    expect(idOf(press("x"), focus({ area, field: "text" })), area).toBeNull();
    expect(idOf(press("r"), focus({ area, field: "text" })), area).toBeNull();
    expect(idOf(press("k", { metaKey: true }), focus({ area, field: "text" })), area).toBe("everywhere");
    // 欄が使わないキーでも、欄の中で効くと書いていなければ、効かない。
    for (const field of ["text", "select"] as const) {
      expect(idOf(press("d", { metaKey: true }), focus({ area, field })), area).toBeNull();
    }
    expect(idOf(press("d", { metaKey: true }), focus({ area, field: "button" })), area).toBe("not_while_typing");
  }
});

test("a held key repeats only the operations that say so; the others are taken but do nothing", () => {
  const held = { repeat: true };
  expect(resolveIn(TABLE, press("r", held), focus(), STATE)).toEqual({
    id: "repeats",
    effect: { kind: "ui", op: { type: "preferences" } },
  });
  expect(resolveIn(TABLE, press("k", { metaKey: true, ...held }), focus(), STATE)).toEqual({
    id: "everywhere",
    effect: null,
  });
});

test("an operation with nothing to do right now is still taken (the browser's default is stopped)", () => {
  expect(resolveIn(TABLE, press("n"), focus(), STATE)).toEqual({ id: "nothing_now", effect: null });
});
