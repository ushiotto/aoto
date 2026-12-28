// 新しい中身を待つあいだ、欄には前の中身が出ている。そこで押した操作の前提は、出ているもの: 見ていないノートには触らない。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, requests, sent } from "./appHarness";
import { REFUSED } from "./appRole";
import { settled } from "./chainHarness";
import { note } from "./fixtures";
import { choose, holdRead, HOOK, isWaiting, notes, onlyNote, openRiff, songOf, undo } from "./openClipSteps";

vi.mock(import("../api"));

beforeEach(openRiff);

/** B を出しているが、アプリは A を開いていると思っている。Undo で B のノートが `after` になり、その中身は、まだ届かない。 */
async function undoneTo(after: ReturnType<typeof note>[]) {
  const first = holdRead();
  await choose("ArrowRight");
  await choose("ArrowLeft");
  vi.mocked(api.readClip).mockResolvedValueOnce(REFUSED);
  await choose("ArrowRight");
  await first();
  expect(notes()).toEqual(["D2"]);
  answering((_, current) => ({ revision: current.revision + 1, project: songOf(after) }));
  const deliver = holdRead();
  undo();
  await settled();
  expect([isWaiting(), notes()]).toEqual([true, ["D2"]]);
  return deliver;
}

test("a key on a kept note is asked for the state that was drawn, not dropped without a word", async () => {
  const deliver = await undoneTo([]);
  fireEvent.keyDown(onlyNote(), { key: "ArrowUp" });
  await settled();
  expect(requests()).toHaveLength(2);
  // アプリは、前提が違うと断る。
  expect(requests()[1]).toMatchObject({ expected_revision: 0, command: { type: "note_move", note: { id: 201 } } });
  await deliver();
});

test("clearing the kept notes never reaches a note that has not been drawn", async () => {
  const deliver = await undoneTo([...HOOK, note({ id: 202, pitch: 53 })]);
  fireEvent.click(screen.getByRole("button", { name: "全消去" }));
  await settled();
  expect(sent()).toMatchObject({ type: "notes_clear", scene: { clip: 51 } });
  expect(requests()[1]).toMatchObject({ expected_revision: 0 });
  await deliver();
});
