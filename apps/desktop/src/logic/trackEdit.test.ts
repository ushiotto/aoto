import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { askingNow, removeAsk, removeTrack, renameTrack } from "./trackEdit";

const BASS = track({ id: 10, name: "Bass" });
const changed = () => {};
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

test("removing names the track by its id, and says whom to tell when what goes along has changed", () => {
  expect(removeTrack(DRUMS, changed)).toEqual({ confirmed: { type: "track_remove", track: { id: 11 } }, changed });
});

test("the question before removing says how many go along, and which", () => {
  expect(removeAsk("Bass", [], false)).toEqual({
    text: "Remove?",
    label: "Bass を消しますか",
    title: "このトラックを消す (Undo で戻せる)",
  });
  expect(removeAsk("Drums", ["Kick", "Hat"], false)).toEqual({
    text: "Remove with 2?",
    label: "Drums と、中の 2 本を消しますか",
    title: "このグループを、中の 2 本 (Kick、Hat) ごと消す (Undo で戻せる)",
  });
});

test("a question asked again says that the members changed, also when none are left", () => {
  const asked = removeAsk("Drums", ["Hat"], true);
  expect([asked.text, asked.label]).toEqual(["Now with 1?", "中身が変わりました。Drums と、中の 1 本を消しますか"]);
  const empty = removeAsk("Drums", [], true);
  expect([empty.text, empty.label]).toEqual(["Now with 0?", "中身が変わりました。Drums を消しますか"]);
});

test("a question is about the members it was asked with; others make it a new one", () => {
  const asked = { members: "1 2", again: false };
  expect(askingNow(asked, "1 2")).toBe(asked);
  expect(askingNow(asked, "1 3")).toEqual({ members: "1 3", again: true });
  expect(askingNow({ members: null, again: true }, "")).toEqual({ members: "", again: true });
  expect(askingNow("idle", "1 3")).toBe("idle");
});
