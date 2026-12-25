// 窓を閉じる: 赤いボタン・⌘W・⌘Q は同じ手順を通り、終える依頼 (`quit`) が通ったときだけ、アプリが終わる。
// 保存していない変更を捨てるのは、人が「保存しない」を選んだときだけ。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, askToClose, external, live, renderApp, requests, seen, serve, strictly } from "./appHarness";
import type { Refusal, Request, View } from "../types";
import { project, view } from "./fixtures";

vi.mock(import("../api"));

const SONG = "/Users/me/song.aoto";
const DIRTY = view({ path: SONG, dirty: true, revision: 4 });
const QUIT = { op: "quit", discard: false };
const DISCARD = { op: "quit", discard: true };

beforeEach(() => {
  serve(view({ path: SONG }));
});

/** 保存にだけ `answer` で答える (ほかは、そのまま通す)。 */
const savingAs =
  (answer: () => Partial<View> | Refusal) =>
  (request: Request): Partial<View> | Refusal =>
    request.op === "save" ? answer() : {};

const dialog = (name = "保存していない変更があります") => screen.findByRole("alertdialog", { name });
const quits = () => requests().filter((request) => request.op === "quit");

test("closing a clean window sends one quit, without discard", async () => {
  await renderApp();
  askToClose();
  expect(await screen.findByText(live("quit"))).toBeDefined();
  expect(requests()).toEqual([{ ...QUIT, ...seen() }]);
});

test("⌘W and ⌘Q take the same path as the red button", async () => {
  const user = await renderApp();
  await user.keyboard("{Meta>}w{/Meta}");
  await screen.findByText(live("quit"));
  expect(requests()).toEqual([{ ...QUIT, ...seen() }]);
});

test("⌘Q on a dirty document asks instead of quitting", async () => {
  serve(DIRTY);
  const user = await renderApp();
  await user.keyboard("{Meta>}q{/Meta}");
  expect(await dialog()).toBeDefined();
  expect(requests()).toEqual([]);
});

test("closing a dirty window asks save / discard / cancel and sends nothing until the answer", async () => {
  serve(DIRTY);
  await renderApp();
  askToClose();
  const asked = await dialog();
  expect(within(asked).getByText("song.aoto に、保存していない変更があります。")).toBeDefined();
  expect(
    within(asked)
      .getAllByRole("button")
      .map((button) => button.textContent),
  ).toEqual(["保存", "保存しない", "キャンセル"]);
  // フォーカスは、現れたあとの effect で置かれる。
  await vi.waitFor(() => {
    expect(document.activeElement).toBe(within(asked).getByRole("button", { name: "保存" }));
  });
  expect(requests()).toEqual([]);
});

test("Escape and Cancel keep the window open and send nothing", async () => {
  serve(DIRTY);
  const user = await renderApp();
  askToClose();
  await dialog();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  askToClose();
  await user.click(within(await dialog()).getByRole("button", { name: "キャンセル" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(requests()).toEqual([]);
});

test("Discard sends quit --discard, expecting the document that was asked about", async () => {
  serve(DIRTY);
  const user = await renderApp();
  askToClose();
  await user.click(within(await dialog()).getByRole("button", { name: "保存しない" }));
  expect(await screen.findByText(live("quit --discard", 4))).toBeDefined();
  expect(requests()).toEqual([{ ...DISCARD, ...seen(4) }]);
});

test("Save saves to the file on screen and quits only after the save went through", async () => {
  serve(DIRTY);
  answering(savingAs(() => ({ dirty: false })));
  const user = await renderApp();
  askToClose();
  await user.click(within(await dialog()).getByRole("button", { name: "保存" }));
  await screen.findByText(live("quit", 4));
  expect(requests()).toEqual([
    { op: "save", path: SONG, ...seen(4) },
    { ...QUIT, ...seen(4) },
  ]);
});

test("a save that fails keeps the window open, says why, and never quits", async () => {
  serve(DIRTY);
  answering(savingAs(() => ({ kind: "rejected", message: "disk full" })));
  const user = await renderApp();
  askToClose();
  await user.click(within(await dialog()).getByRole("button", { name: "保存" }));
  const stopped = await dialog("閉じていません");
  expect(within(stopped).getByRole("alert").textContent).toBe("保存できませんでした: disk full");
  expect(quits()).toEqual([]);
  // 画面に戻って、もう 1 度閉じれば、また選べる。
  await user.click(within(stopped).getByRole("button", { name: "戻る" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  askToClose();
  expect(within(await dialog()).getByRole("button", { name: "保存しない" })).toBeDefined();
});

test("a project without a file asks where to save; giving up the file dialog returns to the question", async () => {
  serve(view({ dirty: true }));
  vi.mocked(api.pickFileToSave).mockResolvedValueOnce(null).mockResolvedValueOnce("/Users/me/new.aoto");
  answering(savingAs(() => ({ dirty: false, path: "/Users/me/new.aoto" })));
  const user = await renderApp();
  askToClose();
  const asked = await dialog();
  expect(within(asked).getByText("このプロジェクトは、まだファイルに保存していません。")).toBeDefined();
  await user.click(within(asked).getByRole("button", { name: "保存先を選んで保存" }));
  await vi.waitFor(() => {
    expect(api.pickFileToSave).toHaveBeenCalledTimes(1);
  });
  expect(requests()).toEqual([]);
  await user.click(within(await dialog()).getByRole("button", { name: "保存先を選んで保存" }));
  await screen.findByText(live("quit"));
  expect(requests()).toEqual([
    { op: "save", path: "/Users/me/new.aoto", ...seen() },
    { ...QUIT, ...seen() },
  ]);
  // 閉じる手順は、捨ててよいかを自分で尋ねる (システムの確認は出さない)。
  expect(api.confirmDiscard).not.toHaveBeenCalled();
});

test("an edit from the CLI while the dialog is up is not discarded: the quit is refused and the question comes back", async () => {
  serve(DIRTY);
  answering(strictly());
  const user = await renderApp();
  askToClose();
  const asked = await dialog();
  external({ project: project({ tempo: 140 }), revision: 5 }, { op: "show" }, false);
  await user.click(within(asked).getByRole("button", { name: "保存しない" }));
  expect((await within(await dialog()).findByRole("alert")).textContent).toContain("画面の外で変更されていた");
  expect(requests()).toEqual([{ ...DISCARD, ...seen(4) }]);
  // 読み直した状態について、もう 1 度選ぶ。
  await user.click(within(await dialog()).getByRole("button", { name: "保存しない" }));
  await screen.findByText(live("quit --discard", 5));
});

test("a quit refused as unsaved asks instead of closing", async () => {
  await renderApp();
  // 読んでから終える依頼が届くまでのあいだに、CLI が編集した。
  answering(() => {
    external({ dirty: true, revision: 1 }, { op: "show" }, false);
    return { kind: "unsaved", message: "the project has unsaved changes" };
  });
  askToClose();
  expect((await within(await dialog()).findByRole("alert")).textContent).toContain(
    "保存していない変更があるので、閉じませんでした",
  );
});

test("the dialog traps the focus and the document's shortcuts do nothing behind it", async () => {
  serve(DIRTY);
  const user = await renderApp();
  askToClose();
  const asked = await dialog();
  const [save, discard, cancel] = within(asked).getAllByRole("button");
  expect(screen.getByRole("main", { hidden: true }).closest("[inert]")).not.toBeNull();
  await vi.waitFor(() => {
    expect(document.activeElement).toBe(save);
  });
  await user.keyboard("{Tab}");
  expect(document.activeElement).toBe(discard);
  await user.keyboard("{Tab}{Tab}");
  expect(document.activeElement).toBe(save);
  await user.keyboard("{Shift>}{Tab}{/Shift}");
  expect(document.activeElement).toBe(cancel);
  await user.keyboard("{Meta>}z{/Meta}{Meta>}s{/Meta}{Meta>}n{/Meta}{Meta>}w{/Meta}{Backspace}");
  expect(requests()).toEqual([]);
  expect(api.confirmDiscard).not.toHaveBeenCalled();
  // Enter は、フォーカスのあるボタンを押す。
  await user.keyboard("{Enter}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(requests()).toEqual([]);
});
