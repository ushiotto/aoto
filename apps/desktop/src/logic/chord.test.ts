import { expect, test } from "vitest";
import { chordOf, isComposing, sameChord, type Press } from "./chord";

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

test("a press becomes a chord: one lower-case letter or the key's name, with ⌘ and ⇧", () => {
  expect(chordOf(press("S", { metaKey: true, shiftKey: true }))).toEqual({ key: "s", meta: true, shift: true });
  expect(chordOf(press("z", { metaKey: true }))).toEqual({ key: "z", meta: true });
  expect(chordOf(press("ArrowLeft"))).toEqual({ key: "ArrowLeft" });
  expect(chordOf(press(" "))).toEqual({ key: " " });
});

test("Ctrl, and Option with a letter, make no chord; an arrow with Option is a chord of its own", () => {
  expect(chordOf(press("s", { metaKey: true, ctrlKey: true }))).toBeNull();
  expect(chordOf(press("s", { metaKey: true, altKey: true }))).toBeNull();
  const arrow = { key: "ArrowLeft", alt: true } as const;
  expect(chordOf(press("ArrowLeft", { altKey: true }))).toEqual(arrow);
  expect([sameChord(arrow, { ...arrow }), sameChord(arrow, { key: "ArrowLeft" })]).toEqual([true, false]);
});

test("a press while composing text is known, however the browser reports it", () => {
  expect(isComposing(press("Enter", { isComposing: true }))).toBe(true);
  // WebKit: 変換を確定する Enter は、isComposing が false で、keyCode が 229。
  expect(isComposing(press("Enter", { keyCode: 229 }))).toBe(true);
  expect(isComposing(press("Enter", { keyCode: 13 }))).toBe(false);
});
