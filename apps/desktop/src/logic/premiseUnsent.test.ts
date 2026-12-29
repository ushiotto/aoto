import { expect, test } from "vitest";
import { isUnsent } from "./premiseUnsent";

const track = { id: 10 };

test("the song, several notes and the macros are not sent from the window yet", () => {
  expect(isUnsent({ type: "macro_add", track, rack: { id: 70 }, name: null })).toBe(true);
  expect(isUnsent({ type: "macro_remove", track, macro: { id: 80 } })).toBe(true);
  expect(isUnsent({ type: "arrange_remove", track, placement: { clip: 90 } })).toBe(true);
  expect(isUnsent({ type: "arrange_return", track: null, now: true })).toBe(true);
});

test("everything else has to say what it relies on", () => {
  expect(isUnsent({ type: "rack_remove", track, rack: { id: 70 } })).toBe(false);
  expect(isUnsent({ type: "track_remove", track })).toBe(false);
});
