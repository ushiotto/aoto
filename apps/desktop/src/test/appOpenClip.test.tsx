// 開いているクリップの中身: 画面が読んだものだけを、いまの中身であるあいだ出す。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { SentOutcome } from "../logic/refusal";
import { external } from "./appHarness";
import { clipBy } from "./appRole";
import { settled } from "./chainHarness";
import { clip, note, project, track } from "./fixtures";
import { choose, contentReads, holdRead, HOOK, isWaiting, notes, openRiff, songOf, undo } from "./openClipSteps";
import { scrollIntoView } from "./scrolling";

vi.mock(import("../api"));

beforeEach(openRiff);

test("until the content of the chosen clip comes, the panel shows neither the old notes nor the empty-slot words", async () => {
  expect(notes()).toEqual(["C2"]);
  const deliver = holdRead();
  await choose("ArrowRight");
  expect(isWaiting()).toBe(true);
  expect(notes()).toEqual([]);
  expect(screen.queryByText(/クリックすると開きます/u)).toBeNull();
  await deliver();
  expect(isWaiting()).toBe(false);
  expect(notes()).toEqual(["D2"]);
  // 前に開いたものへ戻っても、中身は、いまのものを読み直す。
  const back = holdRead();
  await choose("ArrowLeft");
  expect(notes()).toEqual([]);
  await back();
  expect(notes()).toEqual(["C2"]);
  expect(contentReads()).toBe(2);
});

test("content read before a change from elsewhere is not shown; the new one is", async () => {
  const deliver = holdRead();
  await choose("ArrowRight");
  act(() => {
    external({ revision: 1, project: songOf([note({ id: 202, pitch: 52 })]) }, { op: "show" });
  });
  await deliver();
  expect(notes()).toEqual(["E2"]);
});

test("a clip whose read was refused is read again when it is chosen again", async () => {
  const deliver = holdRead();
  await choose("ArrowRight");
  await deliver(true);
  expect(isWaiting()).toBe(true);
  expect(screen.queryAllByText(/クリップの中身を読めません。.*the clip cannot be read/u)).toHaveLength(1);
  await choose("ArrowLeft");
  expect(screen.queryByText(/クリップの中身を読めません/u)).toBeNull();
  await choose("ArrowRight");
  await settled();
  expect(notes()).toEqual(["D2"]);
});

test("the content of a slot that a recording replaced, and its undo and redo, are each shown with their own notes", async () => {
  const other = songOf(HOOK).tracks.slice(1);
  const lead = (id: number, pitch: number, own: number) =>
    project({
      tracks: [track({ clips: [clip({ id, name: "Take", notes: [note({ id: own, pitch })] }), null] }), ...other],
    });
  const steps = [
    { song: lead(60, 55, 301), name: "G2" },
    { song: songOf(HOOK), name: "C2" },
    { song: lead(60, 55, 301), name: "G2" },
    // 同じクリップの中身だけが替わる。
    { song: lead(60, 57, 302), name: "A2" },
  ];
  for (const [at, { song, name }] of steps.entries()) {
    act(() => {
      external({ revision: at + 1, project: song }, { op: "show" });
    });
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ届ける
    await settled();
    expect(notes()).toEqual([name]);
  }
});

test("choosing the same clip again reads nothing", async () => {
  fireEvent.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  await settled();
  act(() => {
    external({}, { op: "show" });
  });
  await settled();
  expect(isWaiting()).toBe(false);
  // 自分の依頼の答えにも、変わっていない中身は付いてこない。
  undo();
  await settled();
  expect(isWaiting()).toBe(false);
  expect(contentReads()).toBe(0);
  expect(notes()).toEqual(["C2"]);
});

test("an answer for a clip that is not open any more is not shown", async () => {
  const held: ((outcome: SentOutcome) => void)[] = [];
  vi.mocked(api.readClip).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        held.push(resolve);
      }),
  );
  await choose("ArrowRight");
  const late = clipBy({ op: "clip_detail", track: { id: 11 }, scene: { clip: 51 } });
  await choose("ArrowLeft");
  await settled();
  held.shift()?.(late);
  await settled();
  expect(notes()).toEqual(["C2"]);
});

test("the chosen slot is brought into sight again when its content comes, because the panel may grow then", async () => {
  const deliver = holdRead();
  scrollIntoView.mockClear();
  await choose("ArrowRight");
  const chosen = document.querySelector(".clip.selected");
  expect(scrollIntoView.mock.contexts).toEqual([chosen]);
  await deliver();
  // ノートも、見えるところへ動かす: 数えるのは、スロットだけ。
  expect(scrollIntoView.mock.contexts.filter((it) => it.matches(".clip"))).toEqual([chosen, chosen]);
  const { length } = scrollIntoView.mock.calls;
  // 同じクリップの新しい中身では、動かさない: 使う人が、ほかのところを見ているかもしれない。
  act(() => {
    external({ revision: 1, project: songOf([note({ id: 209, pitch: 60 })]) }, { op: "show" });
  });
  await settled();
  expect(notes()).toEqual(["C3"]);
  expect(scrollIntoView).toHaveBeenCalledTimes(length);
});
