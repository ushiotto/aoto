import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { removeAsk, removeTrack, renameTrack } from "./trackEdit";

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

test("the question before removing says how many go along", () => {
  expect(removeAsk("Bass", 0)).toEqual({
    text: "Remove?",
    label: "Bass を消しますか",
    title: "このトラックを消す (Undo で戻せる)",
  });
  expect(removeAsk("Drums", 3)).toEqual({
    text: "Remove with 3?",
    label: "Drums と、中の 3 本を消しますか",
    title: "このグループを、中の 3 本ごと消す (Undo で戻せる)",
  });
});
