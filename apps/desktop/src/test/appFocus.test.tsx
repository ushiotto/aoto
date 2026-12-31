// ダイアログとキー: 閉じたあとのフォーカス、うしろへ漏れない Escape、ドラッグの中断、押しっぱなし。
import { fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, askToClose, holdNextAnswer, renderApp, requests, serve } from "./appHarness";
import { clip, note, playing, project, track, view } from "./fixtures";
import { releasePointerCapture } from "./pointerCapture";

vi.mock(import("../api"));

const PROJECT = project({
  tracks: [track({ clips: [clip({ name: "Riff", notes: [note({ id: 100, pitch: 48, start: 1 })] }), null] })],
});
const DIRTY = view({ project: PROJECT, path: "/Users/me/song.aoto", dirty: true, revision: 4 });
const NOTE = /^C2 1 拍目のノート/u;

beforeEach(() => {
  serve(DIRTY);
});

const dialog = (name = "保存していない変更があります") => screen.findByRole("alertdialog", { name });
const openRiff = () => screen.getByRole("button", { name: "Bass シーン1 Riff" });

// レビュー (#93): グリッド → ⌘/ → Esc のあと、フォーカスが body に落ちて、矢印が効かなくなっていた。
test("closing the shortcut list gives the focus back to where it was", async () => {
  const user = await renderApp();
  const grid = screen.getByRole("main");
  grid.focus();
  await user.keyboard("{Meta>}/{/Meta}");
  await dialog("ショートカット");
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(document.activeElement).toBe(grid);
});

test("the focus returns to its origin across the steps of a dialog", async () => {
  const user = await renderApp();
  await user.click(openRiff());
  const target = screen.getByRole("button", { name: NOTE });
  target.focus();
  answering({ kind: "rejected", message: "disk full" });
  askToClose();
  await user.click(within(await dialog()).getByRole("button", { name: "保存" }));
  await user.click(within(await dialog("閉じていません")).getByRole("button", { name: "戻る" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(document.activeElement).toBe(target);
});

// レビュー (#93): 保存中 (選べるものが無い) の Escape が、うしろの欄を閉じ、うしろのドラッグをやめさせ得た。
test("Escape while a dialog offers no way out reaches nothing behind it", async () => {
  const user = await renderApp();
  await user.keyboard("{Meta>},{/Meta}");
  await screen.findByRole("region", { name: "音声の設定" });
  askToClose();
  const asked = await dialog();
  const deliver = holdNextAnswer();
  await user.click(within(asked).getByRole("button", { name: "保存" }));
  await dialog("保存しています…");
  await user.keyboard("{Escape}");
  expect(screen.getByRole("region", { name: "音声の設定", hidden: true })).toBeDefined();
  deliver();
});

test("a dialog that opens in the middle of a drag ends the drag: nothing is sent, the pointer is released", async () => {
  const user = await renderApp();
  await user.click(openRiff());
  const before = requests().length;
  const target = screen.getByRole("button", { name: NOTE });
  fireEvent.pointerDown(target, { button: 0, pointerId: 7, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(target, { pointerId: 7, clientX: 65, clientY: 20 });
  expect(target.className).toBe("note chosen dragging");
  releasePointerCapture.mockClear();
  askToClose();
  await dialog();
  expect(target.className).toBe("note chosen");
  // 放すのは、描かれたあとに走る effect。
  await vi.waitFor(() => {
    expect(releasePointerCapture).toHaveBeenCalledWith(7);
  });
  fireEvent.pointerUp(target, { pointerId: 7, clientX: 65, clientY: 20 });
  expect(requests()).toHaveLength(before);
});

// レビュー (#93): 画面が送り分けていたので、最初の答えの前に 2 回押すと、2 回とも「鳴らす」になっていた。
test.each([
  ["stopped", {}, ["transport_toggle", "transport_stop"]],
  ["playing", playing(10, 50), ["transport_stop", "transport_toggle"]],
])("Space pressed twice before the first answer while %s goes there and back", async (_name, change, types) => {
  serve({ ...DIRTY, ...change });
  const user = await renderApp();
  screen.getByRole("main").focus();
  const deliver = holdNextAnswer();
  await user.keyboard("  ");
  // 押しっぱなしの繰り返しは、送らない。
  expect(fireEvent.keyDown(document.body, { key: " ", repeat: true })).toBe(false);
  deliver();
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(2);
  });
  expect(requests()).toMatchObject(types.map((type) => ({ op: "dispatch", command: { type } })));
});

test("a key still held down when a dialog appears does not press its button", async () => {
  const user = await renderApp();
  askToClose();
  const save = within(await dialog()).getByRole("button", { name: "保存" });
  // `false` は、ボタンを押すという既定の動きを止めたこと。
  expect(fireEvent.keyDown(save, { key: "Enter", repeat: true })).toBe(false);
  expect(fireEvent.keyDown(save, { key: " ", repeat: true })).toBe(false);
  expect(requests()).toEqual([]);
  save.focus();
  await user.keyboard("{Enter}");
  await vi.waitFor(() => {
    expect(requests()[0]).toMatchObject({ op: "save" });
  });
});
