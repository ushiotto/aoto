import { expect, test } from "vitest";
import { project, view } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { asset } from "../test/samplerFixture";
import type { Pad, SampleStatus } from "../types";
import {
  cellsOf,
  chosenOn,
  FIRST_NOTE,
  layersOn,
  liveChoice,
  lowestFor,
  noteToward,
  padsOutside,
  readKeys,
  shiftPads,
  strengthText,
} from "./padGrid";

const seen = (pads: Pad[], state: SampleStatus = "ready") => {
  const track = drumTrack(pads);
  const samples = [{ asset: 70, state, bytes: 0, form: "sound" as const, broken_samples: 0 }];
  return { track, view: view({ project: project({ tracks: [track], assets: [asset(70, "kick.wav")] }), samples }) };
};
const cellOn = (note: number, pads: Pad[], state: SampleStatus = "ready") => {
  const { track, view: shown } = seen(pads, state);
  return cellsOf(shown, track, FIRST_NOTE, null).find((cell) => cell.note === note);
};

test("sixteen notes from C1 are seen, the lowest at the bottom left", () => {
  const { track, view: shown } = seen([]);
  const notes = cellsOf(shown, track, FIRST_NOTE, null).map(({ note }) => note);
  expect(notes).toEqual([48, 49, 50, 51, 44, 45, 46, 47, 40, 41, 42, 43, 36, 37, 38, 39]);
  expect(cellOn(36, [])).toMatchObject({ key: "C1", name: null, layers: 0, trouble: null, words: "C1 空" });
});

test("every note can be reached by moving sixteen at a time, and the ends hold", () => {
  const reached = new Set<number>();
  let lowest = 127;
  for (let step = 0; step < 20; step += 1) {
    lowest = shiftPads(lowest, -1);
    for (let note = lowest; note < lowest + 16; note += 1) reached.add(note);
  }
  expect(lowest).toBe(0);
  expect(reached.size).toBe(128);
  expect(Math.max(...reached)).toBe(127);
  expect(shiftPads(112, 1)).toBe(112);
  expect(shiftPads(shiftPads(FIRST_NOTE, 1), -1)).toBe(FIRST_NOTE);
});

test("the arrows move on the grid and take the view with them only when they leave it", () => {
  expect(noteToward(36, "right")).toBe(37);
  expect(noteToward(36, "up")).toBe(40);
  expect(noteToward(3, "down")).toBe(3);
  expect(noteToward(127, "right")).toBe(127);
  expect(lowestFor(51, 36)).toBe(36);
  expect(lowestFor(52, 36)).toBe(52);
  expect(lowestFor(35, 36)).toBe(20);
  for (let note = 0; note < 128; note += 1) {
    const lowest = lowestFor(note, FIRST_NOTE);
    expect(note).toBeGreaterThanOrEqual(lowest);
    expect(note).toBeLessThan(lowest + 16);
    expect(lowest).toBeLessThanOrEqual(112);
  }
});

test("a cell names its pad, its group and why it is silent", () => {
  expect(cellOn(36, [padOn(1, 36, 70, { name: "Kick", pad_choke: 2 })])).toMatchObject({
    name: "Kick",
    group: 2,
    trouble: null,
    words: "C1 Kick、組 2",
  });
  expect(cellOn(36, [padOn(1, 36, 70)])?.name).toBe("kick.wav");
  expect(cellOn(38, [padOn(1, 38, null)])).toMatchObject({ name: "D1", trouble: "音なし" });
  expect(cellOn(36, [padOn(1, 36, 70, { pad_mute: "enabled" })])?.trouble).toBe("ミュート");
  expect(cellOn(36, [padOn(1, 36, 70)], "missing")?.trouble).toBe("見つからない");
  expect(cellOn(36, [padOn(1, 36, 70)], "loading")?.trouble).toBe("読み込み中");
  expect(cellOn(36, [padOn(1, 36, 70)], "ready")?.trouble).toBeNull();
});

test("strengths on one note share a cell, the weakest first, until another is chosen", () => {
  const [strong, weak] = [padOn(1, 36, 70, { low: 65, name: "Hard" }), padOn(2, 36, 70, { high: 64, name: "Soft" })];
  const { track, view: shown } = seen([strong, weak]);
  expect(layersOn(track, 36)).toEqual([weak, strong]);
  expect(cellOn(36, [strong, weak])).toMatchObject({ name: "Soft", layers: 2, chosen: false, words: "C1 Soft、2 枚" });
  const choice = { track: 10, note: 36, pad: 1 };
  const chosen = cellsOf(shown, track, FIRST_NOTE, choice).filter((cell) => cell.chosen);
  expect(chosen).toMatchObject([{ note: 36, name: "Hard" }]);
  expect(chosenOn(track, { note: 36, pad: 99 })).toEqual(weak);
  expect(chosenOn(track, { note: 37, pad: 1 })).toBeNull();
  expect([strengthText(weak), strengthText(padOn(3, 40, null))]).toEqual(["強さ 1–64", null]);
});

test("pads out of sight are counted, and a choice lasts as long as its track", () => {
  const track = drumTrack([padOn(1, 35, 70), padOn(2, 36, 70), padOn(3, 51, 70), padOn(4, 52, 70), padOn(5, 90, 70)]);
  expect(padsOutside(track, FIRST_NOTE)).toEqual({ below: 1, above: 2 });
  const choice = { track: 10, note: 36, pad: 2 };
  expect(liveChoice(choice, drumTrack([]))).toBe(choice);
  expect(liveChoice(choice, null)).toBeNull();
  expect(liveChoice({ ...choice, track: 11 }, track)).toBeNull();
});

test("typed keys are read only when they make a range that a pad can have", () => {
  const own = { note: 36, low: 10, high: 100 };
  expect(readKeys(own, "note", " 40 ")).toEqual({ note: 40, low: 10, high: 100 });
  expect(readKeys(own, "low", "100")).toEqual({ note: 36, low: 100, high: 100 });
  expect(readKeys(own, "high", "127")).toEqual({ note: 36, low: 10, high: 127 });
  expect(readKeys(own, "note", "0")).toEqual({ note: 0, low: 10, high: 100 });
  for (const typed of ["", "x", "-1", "1.5", "128", "36"]) expect(readKeys(own, "note", typed)).toBeNull();
  expect([readKeys(own, "low", "0"), readKeys(own, "low", "101"), readKeys(own, "high", "9")]).toEqual([
    null,
    null,
    null,
  ]);
});
