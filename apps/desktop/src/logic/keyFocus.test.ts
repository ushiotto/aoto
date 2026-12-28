import { expect, test, vi } from "vitest";
import {
  createKeyTargets,
  cycle,
  fieldOf,
  focusOf,
  keyArea,
  keyOwner,
  keyNote,
  keyParams,
  keyPlays,
  keyTarget,
  seenFrom,
  targetsOn,
  type LocalHandlers,
  type Readable,
  type Seen,
} from "./keyFocus";

/** 属性つきの要素 (DOM の代わり)。 */
const element = (tag: string, attributes: Record<string, string> = {}, parent: Readable | null = null): Readable => ({
  tagName: tag.toUpperCase(),
  getAttribute: (name) => attributes[name] ?? null,
  parentElement: parent,
});
const seen = (tag: string, overrides: Partial<Seen> = {}): Seen => ({
  tag,
  type: null,
  editable: false,
  area: null,
  note: null,
  target: null,
  ...overrides,
});
const NONE = {
  offered: () => [],
  pickedIn: () => null,
  markerIn: () => null,
  notesIn: () => ({ notes: null }),
  lfoIn: () => null,
};
const fieldIn = (focused: Readable) => focusOf(seenFrom(focused), false, NONE).field;

test("the attributes a part declares are read back from the focused element outwards", () => {
  const main = element("main", keyArea("grid"));
  const head = element("div", keyTarget("t1"), main);
  const input = element("input", { type: "text", ...keyTarget("t2") }, head);
  const path = seenFrom(input);
  expect(path.map((at) => at.tag)).toEqual(["input", "div", "main"]);
  expect(path[0]).toMatchObject({ type: "text", target: "t2" });
  expect(path[2]).toMatchObject({ area: "grid" });
  expect(targetsOn(path)).toEqual(["t2", "t1"]);
  expect(seenFrom(null)).toEqual([]);
});

test("text inputs, textareas, selects and contenteditable are fields that keep their keys", () => {
  expect(fieldOf([seen("input")])).toBe("text");
  for (const type of ["text", "search", "number", "email", "password"]) {
    expect(fieldOf([seen("input", { type })]), type).toBe("text");
  }
  expect(fieldOf([seen("textarea")])).toBe("text");
  expect(fieldOf([seen("select")])).toBe("select");
  for (const type of ["button", "submit", "checkbox", "radio"]) {
    expect(fieldOf([seen("input", { type })]), type).toBe("button");
  }
  expect(fieldOf([seen("button")])).toBe("button");
  expect(fieldOf([seen("a")])).toBe("button");
  expect(fieldOf([seen("main")])).toBeNull();
  // フォーカスが、どこにも無い。
  expect(fieldOf(seenFrom(null))).toBeNull();
  expect(focusOf([], false, NONE).field).toBeNull();
});

test("contenteditable is decided by the nearest element that says so, and covers what is inside it", () => {
  const editor = (value: string) => element("div", { contenteditable: value });
  for (const value of ["", "true", "TRUE", "plaintext-only"]) expect(fieldIn(editor(value)), value).toBe("text");
  expect(fieldIn(editor("false"))).toBeNull();
  // レビュー (#93): 編集できる欄の中の、フォーカスできる子 (リンク、メンション) では、保護が外れていた。
  expect(fieldIn(element("span", { tabindex: "0" }, editor("true")))).toBe("text");
  expect(fieldIn(element("a", {}, element("p", {}, editor("true"))))).toBe("text");
  expect(fieldIn(element("button", {}, editor("")))).toBe("text");
  // 「継ぐ」・知らない値は、外側に従う。編集できない島の中は、ふつうの画面。
  expect(fieldIn(element("span", { contenteditable: "inherit" }, editor("true")))).toBe("text");
  expect(fieldIn(element("button", {}, element("span", { contenteditable: "false" }, editor("true"))))).toBe("button");
  // 選択欄は、編集できる欄の中でも選択欄 (Enter も自分で使う)。
  expect(fieldIn(element("select", {}, editor("true")))).toBe("select");
  expect(fieldIn(element("div"))).toBeNull();
});

test("the area is the nearest declared one; outside any, it is global", () => {
  const roll = element("section", keyArea("roll"), element("div", keyArea("grid")));
  const noteButton = element("button", keyNote(100), roll);
  const none = { plays: false, owner: null, params: [], picked: null, marker: null, notes: null, lfo: null, local: [] };
  expect(focusOf(seenFrom(noteButton), false, NONE)).toEqual({ area: "roll", field: "button", note: 100, ...none });
  expect(focusOf(seenFrom(element("body")), false, NONE)).toEqual({ area: "global", field: null, note: null, ...none });
  // Space を渡すのは、宣言した要素だけ。その中や外の要素ではない。
  const played = element("button", keyPlays, roll);
  expect(focusOf(seenFrom(played), false, NONE).plays).toBe(true);
  expect(focusOf(seenFrom(element("button", {}, played)), false, NONE).plays).toBe(false);
  expect(focusOf([seen("main", { area: "nowhere" })], false, NONE).area).toBe("global");
  expect(focusOf([seen("button", { note: "abc" })], false, NONE).note).toBeNull();
});

test("a dial says which device it belongs to and which values it moves, in the order it declares them", () => {
  const card = element("li", keyOwner(1007), element("section", keyArea("chain")));
  const handle = element("div", keyParams("eq_bell1_hz", "eq_bell1_db"), card);
  expect(focusOf(seenFrom(handle), false, NONE)).toMatchObject({
    area: "chain",
    field: null,
    owner: 1007,
    params: ["eq_bell1_hz", "eq_bell1_db"],
  });
  // デバイスの中の、つまみではない部品: デバイスは分かるが、動かす値は無い。
  expect(focusOf(seenFrom(element("button", {}, card)), false, NONE)).toMatchObject({ owner: 1007, params: [] });
});

test("while a dialog is up the area is the dialog, wherever the focus is", () => {
  const inGrid = seenFrom(element("button", {}, element("main", keyArea("grid"))));
  expect(focusOf(inGrid, true, NONE).area).toBe("dialog");
  expect(focusOf([], true, NONE).area).toBe("dialog");
});

test("a declared part takes an operation while the focus is inside it, the innermost first", () => {
  const targets = createKeyTargets();
  const calls: string[] = [];
  const say = (text: string) => () => {
    calls.push(text);
  };
  targets.declare("outer", () => ({ cancel: say("outer cancel"), edit: say("outer edit") }));
  const withdraw = targets.declare("inner", () => ({ cancel: say("inner cancel") }));
  targets.handlerFor("cancel", ["inner", "outer"])?.();
  targets.handlerFor("edit", ["inner", "outer"])?.();
  expect(calls).toEqual(["inner cancel", "outer edit"]);
  expect(targets.offered(["inner", "outer"])).toEqual(["cancel", "edit"]);
  expect(targets.handlerFor("commit", ["inner", "outer"])).toBeNull();
  // 確定・書き換えは、フォーカスがその中にあるときだけ。
  expect(targets.handlerFor("edit", [])).toBeNull();
  withdraw();
  targets.handlerFor("cancel", ["inner", "outer"])?.();
  expect(calls.at(-1)).toBe("outer cancel");
});

test("cancel falls back to the most recently declared part, wherever the focus is", () => {
  const targets = createKeyTargets();
  const calls: string[] = [];
  const say = (text: string) => () => {
    calls.push(text);
  };
  expect(targets.handlerFor("cancel", [])).toBeNull();
  targets.declare("panel", () => ({ cancel: say("panel") }));
  const endDrag = targets.declare("drag", () => ({ cancel: say("drag") }));
  targets.declare("name", () => ({ edit: say("edit") }));
  targets.handlerFor("cancel", [])?.();
  endDrag();
  targets.handlerFor("cancel", ["name"])?.();
  expect(calls).toEqual(["drag", "panel"]);
  expect(targets.offered([])).toEqual(["cancel"]);
  expect(focusOf([], false, targets).local).toEqual(["cancel"]);
});

test("a drag takes cancel before the part that has the focus, and only cancel", () => {
  const targets = createKeyTargets();
  const calls: string[] = [];
  const say = (text: string) => () => {
    calls.push(text);
  };
  const endDrag = targets.declare("drag", () => ({ cancel: say("drag"), commit: say("drag commit") }), "drag");
  targets.declare("panel", () => ({ cancel: say("panel"), commit: say("panel commit") }));
  targets.handlerFor("cancel", ["panel"])?.();
  targets.handlerFor("commit", ["panel"])?.();
  endDrag();
  targets.handlerFor("cancel", ["panel"])?.();
  expect(calls).toEqual(["drag", "panel commit", "panel"]);
});

test("the handlers are read when the key is pressed, not when the part declared them", () => {
  const targets = createKeyTargets();
  const part: { handlers: LocalHandlers } = { handlers: {} };
  targets.declare("part", () => part.handlers);
  expect(targets.offered(["part"])).toEqual([]);
  part.handlers = { commit: () => {} };
  expect(targets.offered(["part"])).toEqual(["commit"]);
});

test("Tab cycles through the buttons of a dialog and wraps at both ends", () => {
  expect(cycle(3, 0, 1)).toBe(1);
  expect(cycle(3, 2, 1)).toBe(0);
  expect(cycle(3, 0, -1)).toBe(2);
  // フォーカスがダイアログの外にあった: 最初 (⇧Tab なら最後) のボタンへ入る。
  expect(cycle(3, -1, 1)).toBe(0);
  expect(cycle(3, -1, -1)).toBe(2);
  expect(cycle(1, 0, 1)).toBe(0);
  expect(cycle(0, -1, 1)).toBe(-1);
});

test("while a dialog is up only what the dialog declared can be cancelled", () => {
  const targets = createKeyTargets();
  const calls: string[] = [];
  const say = (text: string) => () => {
    calls.push(text);
  };
  targets.declare("drag", () => ({ cancel: say("drag") }), "drag");
  targets.declare("dialog", () => ({}), "dialog");
  // 選べるものが無いダイアログ (保存しています…)。フォーカスが、うしろの部品に残っていても。
  expect(targets.handlerFor("cancel", ["dialog"], true)).toBeNull();
  expect(targets.handlerFor("cancel", ["drag"], true)).toBeNull();
  expect(focusOf([], true, targets).local).toEqual([]);
  targets.declare("next", () => ({ cancel: say("dialog") }), "dialog");
  targets.handlerFor("cancel", [], true)?.();
  expect(calls).toEqual(["dialog"]);
});

test("interrupting tells every declared part that a dialog came up, and only those that listen act", () => {
  const targets = createKeyTargets();
  const cancel = vi.fn<() => void>();
  const interrupted = vi.fn<() => void>();
  targets.declare("panel", () => ({ cancel }));
  targets.declare("drag", () => ({ interrupted }));
  targets.interrupt();
  expect(cancel).not.toHaveBeenCalled();
  expect(interrupted).toHaveBeenCalledTimes(1);
});

test("a key is told only to the parts the focus is in", () => {
  const targets = createKeyTargets();
  const heard = { field: vi.fn<(key: string) => void>(), elsewhere: vi.fn<(key: string) => void>() };
  for (const [id, pressed] of Object.entries(heard)) targets.declare(id, () => ({ pressed }));
  targets.pressed("Escape", ["field", "gone"]);
  expect([heard.field.mock.calls, heard.elsewhere.mock.calls]).toEqual([[["Escape"]], []]);
});
