// 開いているクリップの操作: 見ていた中身から作り、別のクリップの読みを待たない。フォーカスも、つかんでいるノートも失わない。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, external, holdNextAnswer, requests, sent } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { clip, note, track } from "./fixtures";
import {
  choose,
  contentReads,
  holdRead,
  HOOK,
  isWaiting,
  notes,
  onlyNote,
  openRiff,
  songOf,
  undo,
} from "./openClipSteps";

import { clipBy, REFUSED } from "./appRole";
vi.mock(import("../api"));

beforeEach(openRiff);

test("a key on a drawn note is sent from what was drawn, though the clip can not be read any more", async () => {
  await choose("ArrowRight");
  await settled();
  vi.mocked(api.readClip).mockResolvedValue(REFUSED);
  onlyNote().focus();
  fireEvent.keyDown(onlyNote(), { key: "ArrowUp" });
  await settled();
  expect(sent()).toMatchObject({ type: "note_move", scene: { clip: 51 }, note: { id: 201 }, pitch: 51 });
  expect(contentReads()).toBe(1);
});

test("an edit is done when its answer comes, however long the content of another clip takes", async () => {
  const deliver = holdNextAnswer();
  undo();
  await settled();
  vi.mocked(api.readClip).mockReturnValue(new Promise(() => {}));
  await choose("ArrowRight");
  undo();
  deliver();
  await settled();
  expect(requests()).toMatchObject([{ command: { type: "undo" } }, { command: { type: "undo" } }]);
  expect(screen.queryByText(/送っていません|応答待ち/u)).toBeNull();
});

test("a change that has nothing to do with the open clip leaves the focus on its note, whatever clip the app has in mind", async () => {
  const deliver = holdRead();
  await choose("ArrowRight");
  // アプリは B を読んだと思っている。答えが届く前に A へ戻る。戻ったことを伝える読みも、まだ届かない。
  vi.mocked(api.readClip).mockReturnValue(new Promise(() => {}));
  await choose("ArrowLeft");
  await deliver();
  const kept = onlyNote();
  kept.focus();
  act(() => {
    external({ revision: 1, project: songOf([note({ id: 209, pitch: 60 })]) }, { op: "show" });
  });
  await settled();
  expect(notes()).toEqual(["C2"]);
  expect(document.activeElement).toBe(kept);
});

test("an answer to an edit elsewhere leaves the focus on the note, and reads nothing", async () => {
  answering((_, current) => ({ revision: current.revision + 1 }));
  const kept = onlyNote();
  kept.focus();
  undo();
  await settled();
  expect(requests()).toHaveLength(1);
  expect(document.activeElement).toBe(kept);
  expect(contentReads()).toBe(0);
});

test("a note can be dragged while another change arrives and the app does not answer a read", async () => {
  vi.mocked(api.readClip).mockReturnValue(new Promise(() => {}));
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
  down(onlyNote(), 25, 100);
  move(onlyNote(), 65, 100);
  act(() => {
    external({ revision: 1, project: songOf([note({ id: 209, pitch: 60 })]) }, { op: "show" });
  });
  up(onlyNote(), 65, 100);
  await settled();
  expect(requests()).toHaveLength(1);
  expect(sent()).toMatchObject({ type: "note_move", scene: { clip: 50 }, note: { id: 101 } });
  expect(contentReads()).toBe(0);
});

test("the answer of an edit carries the new content of the open clip: nothing is read, and the old picture never comes back", async () => {
  const moved = songOf(HOOK);
  answering((_, current) => ({
    revision: current.revision + 1,
    project: {
      ...moved,
      tracks: [track({ clips: [clip({ id: 50, name: "Riff", notes: [] }), null] }), ...moved.tracks.slice(1)],
    },
  }));
  const waited: boolean[] = [];
  const observer = new MutationObserver(() => {
    waited.push(isWaiting());
  });
  observer.observe(document.body, { childList: true, subtree: true });
  const only = screen.getByRole("button", { name: /拍目のノート/u });
  only.focus();
  fireEvent.keyDown(only, { key: "Delete" });
  await settled();
  observer.disconnect();
  expect(requests()).toHaveLength(1);
  expect(notes()).toEqual([]);
  expect(waited).not.toContain(true);
  expect(contentReads()).toBe(0);
});

test("a key on a note that is gone when its turn comes is said not to be sent", async () => {
  answering((_, current) => ({ revision: current.revision + 1, project: songOf([]) }));
  await choose("ArrowRight");
  await settled();
  const deliver = holdNextAnswer();
  undo();
  fireEvent.keyDown(onlyNote(), { key: "ArrowUp" });
  await settled();
  deliver();
  await settled();
  expect(requests()).toHaveLength(1);
  expect(notes()).toEqual([]);
  expect(screen.queryAllByText(/いまの操作は送っていません/u)).toHaveLength(1);
});

test("a clip opened while an answer is late is shown in the state it was read in, and nothing older comes back", async () => {
  await choose("ArrowRight");
  await settled();
  await choose("ArrowLeft");
  await settled();
  // B の音を変える Undo の答えを止めているあいだに、CLI がその音を消す。知らせは、届かない。
  answering((_, current) => ({ revision: current.revision + 1, project: songOf([note({ id: 201, pitch: 51 })]) }));
  const deliver = holdNextAnswer();
  undo();
  await settled();
  external({ revision: 2, project: songOf([]) }, { op: "show" }, false);
  const late = holdRead();
  await choose("ArrowRight");
  expect(notes()).toEqual([]);
  await late();
  expect(isWaiting()).toBe(false);
  deliver();
  await settled();
  expect(notes()).toEqual([]);
  expect(contentReads()).toBe(3);
});

test("a note stays focused and in hand while the new content of its clip is on its way", async () => {
  await choose("ArrowRight");
  await settled();
  // アプリは、A を開いていると思っている: B が変わっても、中身は付いてこない。
  clipBy({ op: "clip_detail", track: { id: 10 }, scene: { clip: 50 } });
  const kept = onlyNote();
  kept.focus();
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
  down(kept, 185, 100);
  move(kept, 225, 100);
  const deliver = holdRead();
  act(() => {
    external({ revision: 1, project: songOf([...HOOK, note({ id: 202, pitch: 53 })]) }, { op: "show" });
  });
  await settled();
  expect(isWaiting()).toBe(true);
  expect(document.activeElement).toBe(kept);
  await deliver();
  expect(notes()).toHaveLength(2);
  expect(document.activeElement).toBe(kept);
  up(kept, 225, 100);
  await settled();
  expect(sent()).toMatchObject({ type: "note_move", note: { id: 201 } });
});

test.each([
  ["a note let go", (kept: HTMLElement) => up(kept, 225, 100)],
  ["a key", (kept: HTMLElement) => fireEvent.keyDown(kept, { key: "ArrowUp" })],
])("%s while the new content is on its way is asked for the state it was seen in", async (_, release) => {
  await choose("ArrowRight");
  await settled();
  clipBy({ op: "clip_detail", track: { id: 10 }, scene: { clip: 50 } });
  const kept = onlyNote();
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
  down(kept, 185, 100);
  move(kept, 225, 100);
  const deliver = holdRead();
  external({ revision: 1, project: songOf([...HOOK, note({ id: 202, pitch: 53 })]) }, { op: "show" });
  await settled();
  release(kept);
  await settled();
  // アプリは、前提が違うと断る。
  expect(requests()).toMatchObject([{ expected_revision: 0 }]);
  await deliver();
});
