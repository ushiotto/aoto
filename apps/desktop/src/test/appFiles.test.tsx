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

  expect(await screen.findByText("$ aoto --live save --overwrite /Users/me/song.aoto")).toBeDefined();
  expect(api.pickFileToSave).toHaveBeenCalledExactlyOnceWith(null);
  expect(api.file).toHaveBeenCalledExactlyOnceWith({
    op: "save",
    path: "/Users/me/song.aoto",
    overwrite: true,
  });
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

// レビュー (#82): テンポ ＋ → 保存 → すぐにテンポ ＋ が同じ合言葉で送られ、保存した状態が、まとめた段の途中に埋もれていた。
test.each([
  ["Save", { op: "save", path: null }],
  ["Open", { op: "open", path: "/Users/me/other.aoto" }],
  ["New", { op: "new" }],
] as const)("%s ends the gesture: the same control right after it starts a new one", async (button, request) => {
  serve(view({ path: "/Users/me/song.aoto" }));
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  // テンポを 1 つ上げると revision が 1 になる。保存・開く・新規では、(このアプリの写しでは) revision は 1 のまま。
  const edited = view({ path: "/Users/me/song.aoto", revision: 1 });
  vi.mocked(api.dispatch).mockResolvedValue(edited);
  vi.mocked(api.file).mockResolvedValue(edited);
  const user = await renderApp();
  const faster = screen.getByRole("button", { name: "テンポを上げる" });

  await user.click(faster);
  expect(vi.mocked(api.dispatch).mock.lastCall?.[1]).toBe("tempo:0");
  await screen.findByText("$ aoto --live --gesture tempo:0 tempo-set 121");
  await user.click(faster);
  expect(vi.mocked(api.dispatch).mock.lastCall?.[1]).toBe("tempo:0");

  await user.click(screen.getByRole("button", { name: button }));
  await vi.waitFor(() => {
    expect(api.file).toHaveBeenLastCalledWith(request);
  });
  await screen.findByText(/^\$ aoto --live (save|open|new)/u);

  await user.click(faster);
  expect(vi.mocked(api.dispatch).mock.lastCall?.[1]).toBe("tempo:1");
});

test("a file request that fails keeps the gesture going", async () => {
  serve(view({ path: "/Users/me/song.aoto" }));
  vi.mocked(api.file).mockRejectedValue("the disk is full");
  const user = await renderApp();
  const faster = screen.getByRole("button", { name: "テンポを上げる" });
  await user.click(faster);
  await user.click(screen.getByRole("button", { name: "Save" }));
  await screen.findByText("the disk is full");
  await user.click(faster);
  expect(vi.mocked(api.dispatch).mock.lastCall?.[1]).toBe("tempo:0");
});
