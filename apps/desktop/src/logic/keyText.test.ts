import { expect, test } from "vitest";
import { OPERATIONS } from "./keymap";
import { chordsOf, keyText } from "./keyText";

test("a press is written with its modifiers in one order, and a sign without shift", () => {
  expect(keyText({ key: "s", meta: true, shift: true })).toBe("cmd+shift+s");
  expect(keyText({ key: "ArrowLeft", shift: true, alt: true, meta: true })).toBe("cmd+alt+shift+left");
  expect(keyText({ key: "F2" })).toBe("f2");
  expect(keyText({ key: "?", meta: true, shift: true })).toBe("cmd+?");
  expect(keyText({ key: "+", meta: true })).toBe("cmd++");
  expect(keyText({ key: " ", shift: true })).toBe("shift+space");
});

test("every default key can be read back from its text", () => {
  for (const chord of OPERATIONS.flatMap(({ chords }) => chords)) {
    const text = keyText(chord);
    expect(chordsOf(text), text).toContainEqual(chord);
    for (const read of chordsOf(text)) expect(keyText(read)).toBe(text);
  }
});
