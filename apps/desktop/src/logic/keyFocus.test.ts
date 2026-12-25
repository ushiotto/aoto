import { expect, test } from "vitest";
import {
  createKeyTargets,
  cycle,
  fieldOf,
  focusOf,
  keyArea,
  keyNote,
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
const NONE = { offered: () => [] };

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
  expect(fieldOf(seen("input"))).toBe("text");
  for (const type of ["text", "search", "number", "email", "password"]) {
    expect(fieldOf(seen("input", { type })), type).toBe("text");
  }
  expect(fieldOf(seen("textarea"))).toBe("text");
  expect(fieldOf(seen("div", { editable: true }))).toBe("text");
  expect(fieldOf(seen("select"))).toBe("select");
  for (const type of ["button", "submit", "checkbox", "radio"]) {
    expect(fieldOf(seen("input", { type })), type).toBe("button");
  }
  expect(fieldOf(seen("button"))).toBe("button");
  expect(fieldOf(seen("a"))).toBe("button");
  expect(fieldOf(seen("main"))).toBeNull();
  // フォーカスが、どこにも無い。
  expect(seenFrom(null).map((at) => fieldOf(at))).toEqual([]);
  expect(focusOf([], false, NONE).field).toBeNull();
});

test("contenteditable counts unless it says false", () => {
  expect(seenFrom(element("div", { contenteditable: "" }))[0]?.editable).toBe(true);
  expect(seenFrom(element("div", { contenteditable: "true" }))[0]?.editable).toBe(true);
  expect(seenFrom(element("div", { contenteditable: "false" }))[0]?.editable).toBe(false);
  expect(seenFrom(element("div"))[0]?.editable).toBe(false);
});

test("the area is the nearest declared one; outside any, it is global", () => {
  const roll = element("section", keyArea("roll"), element("div", keyArea("grid")));
  const noteButton = element("button", keyNote(100), roll);
  expect(focusOf(seenFrom(noteButton), false, NONE)).toEqual({ area: "roll", field: "button", note: 100, local: [] });
  expect(focusOf(seenFrom(element("body")), false, NONE)).toEqual({
    area: "global",
    field: null,
    note: null,
    local: [],
  });
  expect(focusOf([seen("main", { area: "nowhere" })], false, NONE).area).toBe("global");
  expect(focusOf([seen("button", { note: "abc" })], false, NONE).note).toBeNull();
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
