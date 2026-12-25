import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { cancelsConfirm, removeTrack, renameKey, renameTrack, startsRename } from "./trackEdit";

const BASS = track({ id: 10, name: "Bass" });
const DRUMS = track({ id: 11, name: "Drums" });

test("a typed name renames the track, without the spaces around it", () => {
  expect(renameTrack(DRUMS, "Kick")).toEqual({ type: "track_rename", track: { id: 11 }, name: "Kick" });
  expect(renameTrack(BASS, "  Sub Bass ")).toEqual({ type: "track_rename", track: { id: 10 }, name: "Sub Bass" });
  expect(renameTrack(BASS, "ベース")).toEqual({ type: "track_rename", track: { id: 10 }, name: "ベース" });
});

test("an empty name and an unchanged name are not sent", () => {
  expect(renameTrack(BASS, "")).toBeNull();
  expect(renameTrack(BASS, "   ")).toBeNull();
  expect(renameTrack(BASS, "Bass")).toBeNull();
  expect(renameTrack(BASS, " Bass ")).toBeNull();
});

test("removing names the track by its id, not by where it stands", () => {
  expect(removeTrack(DRUMS)).toEqual({ type: "track_remove", track: { id: 11 } });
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
