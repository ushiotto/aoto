// 画面からのファイル操作 (新規・開く・保存)。尋ねること (保存先、変更を捨ててよいか) と、送られる依頼を確かめる。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { renderApp, serve } from "./appHarness";
import { view } from "./fixtures";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

test("Save on an unsaved project asks where to save, then saves there", async () => {
  vi.mocked(api.pickFileToSave).mockResolvedValue("/Users/me/song.aoto");
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Save" }));

  expect(await screen.findByText("$ aoto --live save /Users/me/song.aoto")).toBeDefined();
  expect(api.pickFileToSave).toHaveBeenCalledExactlyOnceWith(null);
  expect(api.file).toHaveBeenCalledExactlyOnceWith({ op: "save", path: "/Users/me/song.aoto" });
});

test("⌘S saves to the current file and ⌘O opens after confirming unsaved changes", async () => {
  serve(view({ path: "/Users/me/song.aoto", dirty: true }));
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  const user = await renderApp();

  await user.keyboard("{Meta>}s{/Meta}");
  expect(await screen.findByText("$ aoto --live save")).toBeDefined();
  expect(api.file).toHaveBeenLastCalledWith({ op: "save", path: null });

  await user.keyboard("{Meta>}o{/Meta}");
  expect(await screen.findByText("$ aoto --live open /Users/me/other.aoto")).toBeDefined();
  expect(api.confirmDiscard).toHaveBeenCalledOnce();
  expect(api.file).toHaveBeenLastCalledWith({ op: "open", path: "/Users/me/other.aoto" });
});

test("New keeps the project when the user declines to discard changes", async () => {
  serve(view({ dirty: true }));
  vi.mocked(api.confirmDiscard).mockResolvedValue(false);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "New" }));

  await vi.waitFor(() => {
    expect(api.confirmDiscard).toHaveBeenCalledOnce();
  });
  expect(api.file).not.toHaveBeenCalled();
  expect(within(screen.getByRole("contentinfo")).getByText("$ aoto --live show")).toBeDefined();
});
