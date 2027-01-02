// キーで開け閉めする欄 (音声の設定、ショートカットの一覧) と、ボタンのツールチップ。
import { fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { lastRequest, renderApp, requests, serve } from "./appHarness";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

test("the buttons show their shortcut, taken from the registry", async () => {
  await renderApp();
  expect(screen.getByRole("button", { name: "Save" }).title).toBe("保存 (⌘S)");
  expect(screen.getByRole("button", { name: "Save As" }).title).toBe("別名で保存 (⇧⌘S)");
  expect(screen.getByRole("button", { name: "New" }).title).toBe("新規プロジェクト (⌘N)");
  expect(screen.getByRole("button", { name: "Undo" }).title).toBe("取り消す (⌘Z)");
  expect(screen.getByRole("button", { name: "Redo" }).title).toBe("やり直す (⇧⌘Z)");
  expect(screen.getByRole("button", { name: "+ Track" }).title).toBe("トラックを足す");
});

test("⌘, opens the audio preferences and Escape closes them", async () => {
  const user = await renderApp();
  await user.keyboard("{Meta>},{/Meta}");
  expect(await screen.findByRole("region", { name: "音声の設定" })).toBeDefined();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("region", { name: "音声の設定" })).toBeNull();
  expect(requests()).toEqual([]);
});

test("⌘/ and the Keys button open the shortcut list; while it is up the document's shortcuts do nothing", async () => {
  const user = await renderApp();
  await user.keyboard("{Meta>}/{/Meta}");
  const list = screen.getByRole("alertdialog", { name: "ショートカット" });
  expect(within(list).getByText("⇧⌘S")).toBeDefined();
  expect(within(list).getByText("aoto --live quit [--discard]")).toBeDefined();
  // うしろの画面は、操作できない。フォーカスは、ダイアログの中から出ない。
  expect(screen.getByRole("main", { hidden: true }).closest("[inert]")).not.toBeNull();
  const close = within(list).getByRole("button", { name: "閉じる (Esc)" });
  await vi.waitFor(() => {
    expect(document.activeElement).toBe(close);
  });
  // Tab は、探す欄・絞る欄・表 (スクロールする) と「閉じる」のあいだを回る。うしろの画面へは出ない。
  await user.keyboard("{Tab}");
  expect(document.activeElement).toBe(within(list).getByRole("textbox"));
  await user.keyboard("{Tab}");
  expect(document.activeElement).toBe(within(list).getByRole("combobox"));
  await user.keyboard("{Tab}");
  expect(document.activeElement).toBe(within(list).getByRole("region", { name: "ショートカットの表" }));
  await user.keyboard("{Tab}");
  expect(document.activeElement).toBe(close);
  await user.keyboard("{Meta>}z{/Meta}{Meta>}s{/Meta} {Delete}");
  expect(requests()).toEqual([]);
  expect(api.pickFileToSave).not.toHaveBeenCalled();

  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await user.click(screen.getByRole("button", { name: "ショートカットの一覧" }));
  expect(screen.getByRole("alertdialog", { name: "ショートカット" })).toBeDefined();
  await user.click(screen.getByRole("button", { name: "閉じる (Esc)" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("a key with Ctrl or Option is left to the system", async () => {
  await renderApp();
  fireEvent.keyDown(document.body, { key: "z", metaKey: true, altKey: true });
  fireEvent.keyDown(document.body, { key: "s", ctrlKey: true });
  await Promise.resolve();
  expect(lastRequest()).toBeUndefined();
});
