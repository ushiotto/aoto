// 前の起動が残した、保存していない作業を、画面から取り戻す・捨てる・あとにする。守りの状態の知らせ。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import {
  answering,
  askToClose,
  external,
  lastRequest,
  live,
  NEXT_DOC,
  renderApp,
  requests,
  seen,
  serve,
  tellProtection,
} from "./appHarness";
import type { Refusal, Request, View } from "../types";
import { recoverable, view } from "./fixtures";

vi.mock(import("../api"));

const SONG = "/Users/me/song.aoto";
const A = recoverable({ journal: "00000000000000b1.0", path: SONG, edits: { kind: "at_least", count: 3 } });
const B = recoverable({ journal: "00000000000000b1.1", path: "/Users/me/other.aoto" });
const LEFT = view({ recovery: [A, B], recovery_bytes: 200 });
const LIST = "前の起動の、保存していない作業があります";
const dialog = (name: string) => screen.findByRole("alertdialog", { name });
const button = (name: string) => screen.getByRole("button", { name });
const mark = () => screen.queryByRole("button", { name: /^未保存の作業/u });

/** ファイルの中身が合わないアプリ役: それでも、と言わない取り戻しは、断る。 */
const mismatching = (request: Request): Partial<View> | Refusal =>
  request.op === "recover" && request.force !== true ? { kind: "conflict", message: "the file changed" } : {};

beforeEach(() => {
  serve(LEFT);
});

test("work left behind is offered at start as one list; later keeps it and leaves a mark that reopens it", async () => {
  const user = await renderApp();
  const list = await dialog(LIST);
  expect(within(list).getAllByRole("listitem")).toHaveLength(2);
  expect(within(list).getByText("2 件、合計 200 B。取り戻すか捨てるまで、消えません。")).toBeDefined();
  expect(document.activeElement).not.toBe(button("song.aoto の作業を捨てる"));

  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(requests()).toEqual([]);

  await user.click(button("未保存の作業 2 件"));
  await dialog(LIST);
  await user.click(button("あとで"));
  expect(document.activeElement).toBe(mark());
  expect(requests()).toEqual([]);
});

test("nothing is offered, and nothing is marked, when no work is left", async () => {
  serve(view());
  await renderApp();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(mark()).toBeNull();
});

test("recovering replaces the document and shows the same line as the CLI", async () => {
  answering({
    document: NEXT_DOC,
    path: SONG,
    dirty: true,
    recovery: [B],
    recovery_bytes: 100,
    recovered: { journal: A.journal, entries: 3, dropped_last_entry: true },
  });
  const user = await renderApp();
  await dialog(LIST);
  await user.click(button("song.aoto の作業を取り戻す"));
  const done = await dialog("作業を取り戻しました");
  expect(within(done).getByText(/落ちる直前の編集 1 つ/u)).toBeDefined();
  expect(requests()).toEqual([{ op: "recover", journal: A.journal, ...seen() }]);
  expect(screen.getByText(live(`recover ${A.journal}`))).toBeDefined();
  await user.click(button("閉じる"));
  expect(mark()?.textContent).toBe("未保存の作業 1 件");
});

test("a file that does not match needs a second answer, and only then --force is sent", async () => {
  answering(mismatching);
  const user = await renderApp();
  await dialog(LIST);
  await user.click(button("song.aoto の作業を取り戻す"));
  await dialog("ファイルの中身が、作業を始めたときと違います");
  expect(document.activeElement).toBe(button("戻る"));
  await user.click(button("それでも取り戻す"));
  expect(await screen.findByText(live(`recover --force ${A.journal}`))).toBeDefined();
});

test("discarding asks first, and removes the entry from the list", async () => {
  answering({ recovery: [B], recovery_bytes: 100 });
  const user = await renderApp();
  await dialog(LIST);
  await user.click(button("song.aoto の作業を捨てる"));
  await dialog("この作業を捨てますか?");
  expect(document.activeElement).toBe(button("戻る"));
  expect(requests()).toEqual([]);
  await user.click(button("捨てる"));
  expect(within(await dialog(LIST)).getAllByRole("listitem")).toHaveLength(1);
  expect(lastRequest()).toEqual({ op: "recovery_discard", journal: A.journal, ...seen() });
});

test("opening a file whose work was left offers it; closing the window takes over without losing it", async () => {
  serve(view());
  await renderApp();
  external({ document: NEXT_DOC, path: SONG, dirty: true, recovery: [{ ...A, current: true }] }, { op: "new" });
  await dialog(LIST);
  askToClose();
  await dialog("保存していない変更があります");
  expect(screen.queryByRole("alertdialog", { name: LIST })).toBeNull();
  expect(requests()).toEqual([]);
});

test("the status bar shows a change of protection that no request caused, until a newer view says otherwise", async () => {
  serve(view());
  const user = await renderApp();
  const status = within(screen.getByRole("contentinfo"));
  const text = "未保存の編集を記録できていません: no space";
  tellProtection({ state: "degraded", reason: "no space" });
  expect(status.getByText(text).title).toBe(text);
  await user.click(button("テンポを上げる"));
  await status.findByText(/tempo-set 121/u);
  expect(status.queryByText(text)).toBeNull();
});

// 独立レビュー (#97) の再現: 帯だけに理由が出て一覧には出ず、そのあとの古い知らせで、帯からも消えた。
test("the list and the status bar show the same protection, and an older notice never hides the warning", async () => {
  const started = { ...LEFT, sequence: "7" };
  serve(started);
  await renderApp();
  const list = within(await dialog(LIST));
  const status = within(screen.getByRole("contentinfo", { hidden: true }));
  const text = "未保存の編集を記録できていません: no space";
  const shown = () => [list.queryByText(text) !== null, status.queryByText(text) !== null];
  expect(shown()).toEqual([false, false]);
  tellProtection({ state: "degraded", reason: "no space" }, started);
  expect(shown()).toEqual([true, true]);
  tellProtection({ state: "protected" }, { ...started, sequence: "6" });
  expect(shown()).toEqual([true, true]);
  tellProtection({ state: "protected" }, { ...started, sequence: "8" });
  expect(shown()).toEqual([false, false]);
});
