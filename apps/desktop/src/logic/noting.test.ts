import { expect, test } from "vitest";
import { track, view } from "../test/fixtures";
import { noteRecorded, noteRecording, recording, studio } from "../test/recordingScene";
import type { NoteRecorded, NoteRecording, View } from "../types";
import { gridOf, isNotedInto, notingText, whyNotNoting } from "./noting";

const seen = (change: Partial<View>) => view({ project: studio(), ...change });
const live = (change: Partial<NoteRecording>, over: Partial<View> = {}) =>
  notingText(seen({ note_recording: noteRecording(change), ...over }), []);
const done = (change: Partial<NoteRecorded>, over: Partial<View> = {}) =>
  notingText(seen({ note_recorded: noteRecorded(change), ...over }), []);
const playing = { runtime: { ...view().runtime, transport: { ...view().runtime.transport, playing: true } } };

test("notes go into the slot of this document only, and the grid is named only when chosen", () => {
  const at = { track: track().id, scene: 2 };
  expect(isNotedInto(seen({ note_recording: noteRecording() }), at)).toBe(true);
  expect(isNotedInto(seen({ note_recording: noteRecording() }), { ...at, scene: 1 })).toBe(false);
  expect(isNotedInto(seen({ note_recording: noteRecording({ document: "00000000000000a1.9" }) }), at)).toBe(false);
  expect([gridOf("none"), gridOf("1/8t")]).toEqual([undefined, "1/8t"]);
});

test("notes are refused beside other notes and a performance, but not beside the input", () => {
  expect(whyNotNoting(seen({}))).toBeNull();
  expect(whyNotNoting(seen({ recording: recording() }))).toBeNull();
  expect(whyNotNoting(seen({ note_recording: noteRecording() }))).toContain("もうノートを録っています");
  expect(whyNotNoting(seen({ song_recording: { turn: 1, clips: 0, knobs: 0 } }))).toContain("「曲に録る」を終えて");
});

test("the wait says what it waits for", () => {
  expect(live({ begun: false })).toMatchObject({ title: "ノートの録音待ち", look: "live" });
  expect(live({ begun: false })?.detail).toContain("再生すると録りはじめます");
  expect(live({ begun: false }, playing)?.detail).toContain("次の境界から録ります");
  expect(live({ begun: false, over: true }, playing)?.detail).toContain("クリップを起動すると");
});

test("the progress says where, how many, and that it is ending", () => {
  expect(live({ notes: 7 })).toMatchObject({ title: "ノートを録音中", detail: "Bass › シーン 2 · 7 音" });
  expect(live({ over: true })?.detail).toContain("に重ねる");
  expect(live({ stopping: true })?.title).toBe("ノートを録り終えます");
});

test("a result with nothing to warn of says how many notes went where", () => {
  expect(done({ notes: 12 })).toEqual({
    label: "ノートの録音の結果",
    title: "ノートを録りました (12 個)",
    detail: "Bass › シーン 2",
    look: "done",
  });
  expect(done({ scene: null, notes: 0 })).toMatchObject({
    title: "何も弾いていないので、何も置いていません",
    look: "done",
  });
});

test.each<[Partial<NoteRecorded>, string]>([
  [{ left_out: 2 }, "2 音は、録る範囲の外か、上限を超える"],
  [{ lost: 4 }, "4 回は、音にもノートにもなりませんでした"],
  [{ bent: true }, "ベンドは、ノートに入りません"],
  [{ as_asked: false, scene: 3 }, "なくなったので、Bass › シーン 3 に置きました"],
  [{ as_asked: false, scene: 3, new_scene: true }, "シーンを足して、Bass › シーン 3"],
  [{ end: "clip_full" }, "ノートでいっぱい"],
])("%j is told and marked", (change, text) => {
  const found = done(change);
  expect(found?.detail).toContain(text);
  expect(found?.look).toBe("troubled");
});

test("notes that could not be placed say why in the words of the window, and how many were played", () => {
  const change = { scene: null, notes: 0, left_out: 5, problem: "the project holds too many" };
  const found = done({ ...change, why: { name: "too_many_parts", of: { found: 400_001 } } });
  expect(found).toMatchObject({ title: "弾いた音を、クリップに置けませんでした", look: "troubled" });
  expect(found?.detail).toContain("400001 個");
  expect(found?.detail).toContain("弾いたのは 5 音です");
  expect(found?.detail).not.toContain("too many");
  // データのない理由 (ディスクなど) は、アプリの文のまま。
  expect(done(change)?.detail).toContain("the project holds too many");
});

test("another document hears only of notes that were thrown away", () => {
  const document = "00000000000000a1.9";
  expect(done({ document })).toBeNull();
  expect(done({ document, end: "document_replaced", scene: null, left_out: 0 })).toBeNull();
  expect(done({ document, end: "document_replaced", scene: null, left_out: 5 })).toMatchObject({
    title: "弾いた音は、クリップに置かずに捨てました",
    look: "troubled",
  });
});

test("a result that was put away stays away, and no recording says nothing", () => {
  expect(notingText(seen({ note_recorded: noteRecorded() }), ["notes-1"])).toBeNull();
  expect(notingText(seen({}), [])).toBeNull();
});
