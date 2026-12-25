// 画面からのファイル操作 (新規・開く・保存)。尋ねること (保存先、変更を捨ててよいか) と、送られる依頼を確かめる。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import {
  answering,
  external,
  gestureKey,
  lastRequest,
  live,
  NEXT_DOC,
  reads,
  renderApp,
  requests,
  seen,
  serve,
  strictly,
} from "./appHarness";
import { project, view } from "./fixtures";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

test("Save on an unsaved project asks where to save, then saves there", async () => {
  vi.mocked(api.pickFileToSave).mockResolvedValue("/Users/me/song.aoto");
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Save" }));

  expect(await screen.findByText(live("save /Users/me/song.aoto"))).toBeDefined();
  expect(api.pickFileToSave).toHaveBeenCalledExactlyOnceWith(null);
  expect(requests()).toEqual([{ op: "save", path: "/Users/me/song.aoto", ...seen() }]);
});

// 独立レビュー (#89): 別名で保存は「上書きする」印なしで送る。断られたら、同じ場所へのもう 1 度の保存が、断りで見た版を置き換える。
test("Save As never overwrites unasked: a refusal shows what is there, and saving there again replaces that version", async () => {
  const found = { bytes: 12, sha256: "ab".repeat(32) };
  serve(view({ path: "/Users/me/song.aoto" }));
  vi.mocked(api.pickFileToSave).mockResolvedValue("/Users/me/other.aoto");
  answering((request) =>
    request.op === "save" && request.overwrite === undefined
      ? { kind: "conflict", message: "there is already a file", found }
      : { path: "/Users/me/other.aoto" },
  );
  const user = await renderApp();
  const status = within(screen.getByRole("contentinfo"));

  await user.click(screen.getByRole("button", { name: "Save As" }));
  expect(
    await status.findByText(/上書きしませんでした: there is already a file — 同じ場所へもう 1 度保存すると/u),
  ).toBeDefined();
  expect(requests()).toEqual([{ op: "save", path: "/Users/me/other.aoto", ...seen() }]);

  await user.click(screen.getByRole("button", { name: "Save As" }));
  const token = `sha256:${found.sha256}:${found.bytes}`;
  expect(await status.findByText(live(`save --overwrite ${token} /Users/me/other.aoto`))).toBeDefined();
  expect(lastRequest()).toEqual({ op: "save", path: "/Users/me/other.aoto", overwrite: found, ...seen() });
  expect(status.getByText("ok")).toBeDefined();
});

test("the status bar keeps saying that unsaved edits are not journalled until the app says they are", async () => {
  serve(view({ protection: { state: "degraded", reason: "no storage space" } }));
  answering({ protection: { state: "protected" }, revision: 1 });
  const user = await renderApp();
  const status = within(screen.getByRole("contentinfo"));
  const notice = await status.findByText("未保存の編集を記録できていません");
  expect(notice.title).toBe("未保存の編集を記録できていません: no storage space");

  await user.click(screen.getByRole("button", { name: "テンポを上げる" }));
  await status.findByText(/^\$ aoto --live tempo-set 121 /u);
  expect(status.queryByText("未保存の編集を記録できていません")).toBeNull();
});

test("⌘S saves to the file on screen and ⌘O opens after confirming unsaved changes", async () => {
  serve(view({ path: "/Users/me/song.aoto", dirty: true, revision: 4 }));
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  const user = await renderApp();

  await user.keyboard("{Meta>}s{/Meta}");
  // 保存先は、見ていたファイルの場所を書いて送る。
  expect(await screen.findByText(live("save /Users/me/song.aoto", 4))).toBeDefined();
  expect(lastRequest()).toEqual({ op: "save", path: "/Users/me/song.aoto", ...seen(4) });

  await user.keyboard("{Meta>}o{/Meta}");
  expect(await screen.findByText(live("open /Users/me/other.aoto", 4))).toBeDefined();
  expect(api.confirmDiscard).toHaveBeenCalledOnce();
  expect(lastRequest()).toEqual({ op: "open", path: "/Users/me/other.aoto", ...seen(4) });
});

test("New keeps the project when the user declines to discard changes", async () => {
  serve(view({ dirty: true }));
  vi.mocked(api.confirmDiscard).mockResolvedValue(false);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "New" }));

  await vi.waitFor(() => {
    expect(api.confirmDiscard).toHaveBeenCalledOnce();
  });
  expect(requests()).toEqual([]);
  expect(within(screen.getByRole("contentinfo")).getByText("$ aoto --live show")).toBeDefined();
});

// レビュー (#79): 「捨ててよいか」を確かめたあと、ファイルを選んでいるあいだに CLI が編集すると、その編集を確認なしに捨てていた。
test("an edit from the CLI while the open dialog is up is not discarded: the app refuses, the screen reloads", async () => {
  serve(view({ dirty: true, revision: 4 }));
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  // ファイルを選んでいるあいだに、CLI がテンポを変える (通知は、まだ画面に届いていない)。
  vi.mocked(api.pickFileToOpen).mockImplementation(() => {
    external({ project: project({ tempo: 140 }), revision: 5 }, { op: "show" }, false);
    return Promise.resolve("/Users/me/other.aoto");
  });
  // アプリは、前提 (revision 4) がいま (5) と違うので、何も変えずに断る。
  answering(strictly({ document: NEXT_DOC }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Open" }));

  // 確かめたときの文書と revision を添えて送り、断られたら読み直すだけ。開き直しは送らない。
  expect(
    await screen.findByText("画面の外で変更されていたので、実行せずに読み直しました: revision is 5"),
  ).toBeDefined();
  expect(await screen.findByText("140.00")).toBeDefined();
  expect(requests()).toEqual([{ op: "open", path: "/Users/me/other.aoto", ...seen(4) }]);
  expect(screen.getByText(live("open /Users/me/other.aoto", 4))).toBeDefined();
});

// レビュー (#82): テンポ ＋ → 保存 → すぐにテンポ ＋ が同じ合言葉で送られ、保存した状態が、まとめた段の途中に埋もれていた。
test.each([
  ["Save", { op: "save", path: "/Users/me/song.aoto" }],
  ["Open", { op: "open", path: "/Users/me/other.aoto" }],
  ["New", { op: "new" }],
] as const)("%s ends the gesture: the same control right after it starts a new one", async (button, request) => {
  serve(view({ path: "/Users/me/song.aoto" }));
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  // テンポを 1 つ上げると revision が 1 になる。保存・開く・新規では、(このアプリ役では) revision は 1 のまま。
  answering({ revision: 1 });
  const user = await renderApp();
  const faster = screen.getByRole("button", { name: "テンポを上げる" });

  await user.click(faster);
  expect(gestureKey()).toBe("tempo:0");
  await screen.findByText(live("tempo-set 121", 0, "tempo:0"));
  await user.click(faster);
  expect(gestureKey()).toBe("tempo:0");

  await user.click(screen.getByRole("button", { name: button }));
  await vi.waitFor(() => {
    expect(lastRequest()).toEqual({ ...request, ...seen(1) });
  });
  await screen.findByText(/^\$ aoto --live (save|open|new)( |$)/u);

  await user.click(faster);
  expect(gestureKey()).toBe("tempo:1");
});

// 保存を頼んだ時点で、ジェスチャーは終わる (答えを待たない: レビュー #86)。断られても、続きには戻さない:
// Undo の段が 1 つ増えるだけで、失うものはない。
test("a file request that fails does not reload, and the gesture it ended stays ended", async () => {
  serve(view({ path: "/Users/me/song.aoto" }));
  const user = await renderApp();
  const faster = screen.getByRole("button", { name: "テンポを上げる" });
  await user.click(faster);
  answering({ kind: "rejected", message: "the disk is full" });
  await user.click(screen.getByRole("button", { name: "Save" }));
  await screen.findByText("the disk is full");
  // 保存の前に確かめるための 1 回だけ読む (起動時と合わせて 2 回)。断られたあとには読み直さない。
  expect(reads()).toBe(2);
  answering({});
  await user.click(faster);
  // 画面の revision は 0 のまま (このアプリ役は進めない)。同じ「tempo:0」をもう 1 度使わない。
  expect(gestureKey()).toBe("tempo:0.1");
});
