import { expect, test } from "vitest";
import { cancelsConfirm, removeTrack, renameKey, renameTrack, startsRename } from "./trackEdit";

test("a typed name renames the track, without the spaces around it", () => {
  expect(renameTrack(2, "Drums", "Kick")).toEqual({ type: "track_rename", track: 2, name: "Kick" });
  expect(renameTrack(1, "Bass", "  Sub Bass ")).toEqual({ type: "track_rename", track: 1, name: "Sub Bass" });
  expect(renameTrack(1, "Bass", "ベース")).toEqual({ type: "track_rename", track: 1, name: "ベース" });
});

test("an empty name and an unchanged name are not sent", () => {
  expect(renameTrack(1, "Bass", "")).toBeNull();
  expect(renameTrack(1, "Bass", "   ")).toBeNull();
  expect(renameTrack(1, "Bass", "Bass")).toBeNull();
  expect(renameTrack(1, "Bass", " Bass ")).toBeNull();
});

test("removing names the track by its number", () => {
  expect(removeTrack(3)).toEqual({ type: "track_remove", track: 3 });
});

test("Enter or F2 on the name starts renaming", () => {
  expect(startsRename({ key: "Enter" })).toBe(true);
  expect(startsRename({ key: "F2" })).toBe(true);
  expect(startsRename({ key: " " })).toBe(false);
  expect(startsRename({ key: "a" })).toBe(false);
});

test("in the name field Enter commits and Escape cancels", () => {
  expect(renameKey({ key: "Enter", isComposing: false })).toBe("commit");
  expect(renameKey({ key: "Escape", isComposing: false })).toBe("cancel");
  expect(renameKey({ key: "a", isComposing: false })).toBeNull();
  expect(renameKey({ key: "Tab", isComposing: false })).toBeNull();
});

test("keys that belong to the input method do nothing", () => {
  expect(renameKey({ key: "Enter", isComposing: true })).toBeNull();
  expect(renameKey({ key: "Escape", isComposing: true })).toBeNull();
});

test("Escape cancels the confirmation", () => {
  expect(cancelsConfirm({ key: "Escape" })).toBe(true);
  expect(cancelsConfirm({ key: "Enter" })).toBe(false);
});
