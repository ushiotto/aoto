// クリップを運ぶ: ドラッグと、⌥ ドラッグ (キーは appClipPaste.test.tsx)。運んでいるあいだに中身が替わったとき。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { askToClose, external, live, NEXT_DOC, seen, lastRequest } from "./appHarness";
import { down, settled, up } from "./chainHarness";
import { clip, project, track } from "./fixtures";
import { carry, changed, commandsSent, marks, openSession, over, release, RIFF, said, slot, song } from "./moveHarness";
import { releasePointerCapture } from "./pointerCapture";

vi.mock(import("../api"));

const FROM = { track: { id: 10 }, scene: { clip: 50 } };
const TO_DRUMS = { to_track: { id: 11 }, to_scene: { id: 1 } };
const other = clip({ id: 99, name: "Other" });

test("dragging a clip onto an empty slot moves it: one command, a mark on the way, and the selection follows", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1");
  expect(marks("Bass シーン1")).toEqual(["lifted", "carrying"]);
  expect(marks("Drums シーン1")).toEqual(["landing"]);
  expect(slot("Drums シーン1").textContent).toContain("→ Riff");
  expect(said()).toBe("「Riff」を Drums シーン1 へ移す");
  release(grabbed);
  // 移すだけ。離したときのクリックで、起動も停止もしない。
  expect(await commandsSent()).toEqual([{ type: "clip_move", ...FROM, ...TO_DRUMS }]);
  expect(lastRequest()).toMatchObject(seen());
  expect(screen.getByText(live("clip-move id:10 clip:50 id:11 id:1"))).toBeDefined();
  expect(slot("Drums シーン1").classList.contains("selected")).toBe(true);
  expect(marks("Drums シーン1")).toEqual([]);
  expect(said()).toBe("");
});

test("Option copies: the way is the one held when the button is let go", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1", { altKey: true });
  expect(marks("Bass シーン1")).toEqual(["lifted", "copying"]);
  expect(slot("Drums シーン1").textContent).toContain("＋ Riff");
  over(grabbed, slot("Drums シーン1"));
  expect(slot("Drums シーン1").textContent).toContain("→ Riff");
  release(grabbed, { altKey: true });
  expect(await commandsSent()).toEqual([{ type: "clip_copy", ...FROM, ...TO_DRUMS }]);
  expect(slot("Bass シーン1").textContent).toContain("Riff");
});

test("a slot that cannot take the clip says so before the release, and nothing is sent", async () => {
  await openSession();
  for (const [name, reason] of [
    ["Drums シーン2", "もうクリップがあります"],
    ["Loops シーン2", "オーディオトラックに置けません"],
  ] as const) {
    const grabbed = carry(name);
    expect(marks(name)).toEqual(["refused"]);
    expect(marks("Bass シーン1")).toEqual(["lifted", "nowhere"]);
    expect(said()).toContain(reason);
    release(grabbed);
  }
  // もとのスロットの上と、スロットの外。
  release(carry("Bass シーン1"));
  const grabbed = carry("Drums シーン1");
  over(grabbed, document.body);
  expect(marks("Drums シーン1")).toEqual([]);
  release(grabbed);
  over(grabbed, slot("Drums シーン1"));
  expect(await commandsSent()).toEqual([]);
});

test("a click with a small shake still launches, and so does the next click after a drag", async () => {
  await openSession();
  const grabbed = slot("Bass シーン1");
  down(grabbed, 10, 10);
  fireEvent.pointerMove(grabbed, { button: 0, pointerId: 5, clientX: 13, clientY: 12 });
  up(grabbed, 13, 12);
  fireEvent.click(grabbed, { detail: 1 });
  expect(await commandsSent()).toEqual([{ type: "clip_launch", ...FROM }]);
  const dragged = carry("Drums シーン2");
  release(dragged);
  // ドラッグのあと、キーボードで押したもの (`detail` が 0) は、いつもどおり。
  release(carry("Drums シーン2"));
  fireEvent.click(slot("Bass シーン1"), { detail: 0 });
  down(dragged, 10, 10);
  up(dragged, 10, 10);
  fireEvent.click(dragged, { detail: 1 });
  expect((await commandsSent()).map(({ type }) => type)).toEqual(["clip_launch", "clip_launch", "clip_launch"]);
});

test("an empty slot and another button start no drag", async () => {
  await openSession();
  const empty = slot("Bass シーン2");
  down(empty, 10, 10);
  over(empty, slot("Drums シーン1"));
  const grabbed = slot("Bass シーン1");
  down(grabbed, 10, 10, { button: 2 });
  over(grabbed, slot("Drums シーン1"));
  expect(marks("Drums シーン1")).toEqual([]);
  expect(said()).toBe("");
});

test.each([
  ["Escape", () => void fireEvent.keyDown(document.body, { key: "Escape" })],
  ["the window going to the back", () => void fireEvent.blur(window)],
  ["a dialog", askToClose],
  ["losing the pointer", () => void fireEvent.pointerCancel(slot("Bass シーン1"), { pointerId: 5 })],
])("%s ends the drag, and the release sends nothing", async (_, end) => {
  await openSession();
  const grabbed = carry("Drums シーン1");
  releasePointerCapture.mockClear();
  end();
  await settled();
  expect(marks("Drums シーン1")).toEqual([]);
  expect(releasePointerCapture).toHaveBeenCalled();
  over(grabbed, slot("Drums シーン1"));
  expect(marks("Drums シーン1")).toEqual([]);
  release(grabbed);
  const moved = (await commandsSent()).filter(({ type }) => type.startsWith("clip_"));
  expect(moved).toEqual([]);
});

const WITHOUT_DRUMS = project({ ...song(), tracks: song().tracks.filter(({ id }) => id !== 11) });
const ONE_SCENE = project({ ...song(), scenes: song().scenes.slice(1), tracks: [track({ clips: [null] })] });
test.each([
  ["the clip is deleted", song([null, null])],
  ["the clip is moved away", song([null, RIFF])],
  ["the clip is replaced", song([other, null])],
  ["the track under the pointer is removed", WITHOUT_DRUMS],
  ["the scene under the pointer is removed", ONE_SCENE],
])("the drag ends when %s, and stays ended when it comes back", async (_, now) => {
  await openSession();
  const grabbed = carry("Drums シーン1");
  changed(1, { project: now });
  expect(said()).toBe("");
  changed(2, { project: song() });
  expect(marks("Bass シーン1")).toEqual([]);
  release(grabbed);
  expect((await commandsSent()).filter(({ type }) => type !== "clip_launch")).toEqual([]);
});

test("another document ends the drag, even with the same ids in it", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1");
  changed(0, { document: NEXT_DOC });
  await settled();
  expect(said()).toBe("");
  release(grabbed);
  expect((await commandsSent()).filter(({ type }) => type.startsWith("clip_m"))).toEqual([]);
});

test("a slot that is filled meanwhile turns into a refused one", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1");
  changed(1, { project: song([RIFF, null], [other, null]) });
  expect(marks("Drums シーン1")).toEqual(["refused"]);
  release(grabbed);
  expect(await commandsSent()).toEqual([]);
});

test("a track removed on the left shifts the numbers, not the target", async () => {
  const extra = track({ id: 12, name: "Extra" });
  const initial = song();
  await openSession(project({ ...initial, tracks: [extra, ...initial.tracks] }));
  const grabbed = carry("Drums シーン1");
  changed(1, { project: initial });
  expect(marks("Drums シーン1")).toEqual(["landing"]);
  release(grabbed);
  expect(await commandsSent()).toEqual([{ type: "clip_move", ...FROM, ...TO_DRUMS }]);
});

test("a move that waited while the target was filled is not sent, and says so", async () => {
  await openSession();
  const grabbed = carry("Drums シーン1");
  // CLI が埋めたことを、画面はまだ知らない: 依頼は古い前提で断られる。
  external({ revision: 1, project: song([RIFF, null], [other, null]) }, { op: "show" }, false);
  release(grabbed);
  await settled();
  expect(slot("Drums シーン1").textContent).toContain("Other");
  expect(slot("Bass シーン1").textContent).toContain("Riff");
  expect(slot("Drums シーン1").classList.contains("selected")).toBe(false);
});
