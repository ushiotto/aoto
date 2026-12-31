// 重ねて録っているノートの知らせを集める: 足した順に並び、飛んだら頼み直し、別の録音・別のクリップのものは出さない。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { noteRecording } from "../test/recordingScene";
import type { NewNote, OverdubChange } from "../types";
import { hearOverdubbed, overdubbedIn, type Overdubbed } from "./overdubbed";

const DOC = view().document;
const note = (pitch: number): NewNote => ({ pitch, start: 0, length: 0.5, velocity: 90 });
const change = (number: number, pitches: number[], over: Partial<OverdubChange> = {}): OverdubChange => ({
  document: DOC,
  take: "notes-1",
  clip: 50,
  number,
  whole: number === 1,
  notes: pitches.map((pitch) => note(pitch)),
  ...over,
});
const after = (...changes: OverdubChange[]) =>
  changes.reduce<{ held: Overdubbed | null; missed: boolean }>(({ held }, own) => hearOverdubbed(held, own), {
    held: null,
    missed: false,
  });
const pitches = (held: Overdubbed | null) => held?.notes.map(({ name, note: { pitch } }) => [name, pitch]);

test("足したものだけが届いて、前のものは名前ごと残る", () => {
  const { held, missed } = after(change(1, [60, 62]), change(2, [64]));
  expect(missed).toBe(false);
  expect(pitches(held)).toEqual([
    [0, 60],
    [1, 62],
    [2, 64],
  ]);
});

test("番号が飛んだら、足さずに頼み直し、全体が届けば続く", () => {
  const jumped = after(change(1, [60]), change(3, [64]));
  expect(jumped.missed).toBe(true);
  expect(pitches(jumped.held)).toEqual([[0, 60]]);
  const whole = hearOverdubbed(jumped.held, change(4, [60, 62, 64], { whole: true }));
  expect(pitches(whole.held)).toHaveLength(3);
});

test("同じ知らせが 2 度届いても、2 度は足さない", () => {
  expect(pitches(after(change(1, [60]), change(2, [62]), change(2, [62])).held)).toHaveLength(2);
});

test("はじめを聞いていない録音の続きは、持たずに頼み直す", () => {
  expect(after(change(1, [60]), change(2, [62], { take: "notes-2" }))).toEqual({ held: null, missed: true });
  expect(after(change(2, [62]))).toEqual({ held: null, missed: true });
});

test("出すのは、表示が録っていると言う録音の、そのクリップのものだけ", () => {
  const { held } = after(change(1, [60]));
  const live = view({ note_recording: noteRecording({ over: true }) });
  expect(overdubbedIn(live, held, 50)).toHaveLength(1);
  expect(overdubbedIn(live, held, 51)).toHaveLength(0);
  expect(overdubbedIn(view(), held, 50)).toHaveLength(0);
  expect(overdubbedIn({ ...live, document: "00000000000000a1.1" }, held, 50)).toHaveLength(0);
  expect(overdubbedIn(view({ note_recording: noteRecording({ take: "notes-2" }) }), held, 50)).toHaveLength(0);
});
