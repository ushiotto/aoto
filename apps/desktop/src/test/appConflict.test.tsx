// 保存が競合として断られたとき、画面のダイアログから、見た版だけを置き換える・別の場所へ保存する・開き直す・やめる。
import { fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { FileIdentity, Refusal, Request } from "../types";
import { answering, askToClose, external, lastRequest, live, renderApp, requests, seen, serve } from "./appHarness";
import { tick } from "./closeHarness";
import { view } from "./fixtures";

vi.mock(import("../api"));

const SONG = "/Users/me/song.aoto";
const OTHER = "/Users/me/other.aoto";
const FOUND: FileIdentity = { bytes: 12, sha256: "ab".repeat(32) };
const NEWER: FileIdentity = { bytes: 13, sha256: "cd".repeat(32) };
const TOKEN = `sha256:${FOUND.sha256}:12`;
const conflict = (found: FileIdentity): Refusal => ({ kind: "conflict", message: "the file changed", found });
/** ディスクの版が `found` のアプリ役: その版を置き換えると言わない保存は、断る。 */
const guarding = (found: FileIdentity) => (request: Request) => {
  if (request.op !== "save") return {};
  return request.overwrite?.sha256 === found.sha256 ? { path: request.path, dirty: false } : conflict(found);
};
const CHANGED = "ファイルが、ほかで書き換えられています";
const AGAIN = "確かめているあいだに、ファイルがまた変わりました";
const THERE = "保存先に、もうファイルがあります";
const dialog = (name: string) => screen.findByRole("alertdialog", { name });
const button = (name: string) => screen.getByRole("button", { name });

beforeEach(() => {
  serve(view({ path: SONG, dirty: true, revision: 4 }));
  answering(guarding(FOUND));
});

test("a save conflict names the file and the version found; overwriting replaces exactly that version", async () => {
  const user = await renderApp();
  await user.click(button("Save"));
  const asked = await dialog(CHANGED);
  expect(within(asked).getByText(SONG)).toBeDefined();
  expect(within(asked).getByText("ディスクにある版: 12 B (sha256 abababababab…)")).toBeDefined();
  expect(requests()).toEqual([{ op: "save", path: SONG, ...seen(4) }]);

  await user.click(button("この版を置き換える"));
  expect(await screen.findByText(live(`save --overwrite ${TOKEN} ${SONG}`, 4))).toBeDefined();
  expect(lastRequest()).toEqual({ op: "save", path: SONG, overwrite: FOUND, ...seen(4) });
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("a version that appeared after the dialog is not overwritten: it is shown first", async () => {
  const user = await renderApp();
  await user.click(button("Save"));
  await dialog(CHANGED);
  answering(guarding(NEWER));
  await user.click(button("この版を置き換える"));
  const again = await dialog("確かめているあいだに、ファイルがまた変わりました");
  expect(within(again).getByText("ディスクにある版: 13 B (sha256 cdcdcdcdcdcd…)")).toBeDefined();
  expect(lastRequest()).toMatchObject({ overwrite: FOUND });
});

// 独立レビュー (#97) の再現: 1 打目への断りが速いと、2 打目 (detail=2) が、同じ場所に出た新しい版への同意になった。
test("the second half of a double click never consents to the version that has just appeared", async () => {
  const user = await renderApp();
  await user.click(button("Save"));
  await dialog(CHANGED);
  answering(guarding(NEWER));
  const place = 2;
  const pressed = (detail: number) => {
    const target = within(screen.getByRole("alertdialog")).getAllByRole("button")[place];
    if (target === undefined) throw new Error("ボタンがありません");
    fireEvent.click(target, { detail });
  };
  pressed(1);
  await dialog(AGAIN);
  pressed(2);
  await tick();
  expect(requests()).toHaveLength(2);
  expect(lastRequest()).toMatchObject({ overwrite: FOUND });
  expect(screen.getByRole("alertdialog", { name: AGAIN })).toBeDefined();

  // 遅い 2 打目 (ダブルクリックとは数えられない) でも、まだ何も送らない。新しい版を、別に確かめる。
  pressed(1);
  await dialog("新しい版を置き換えますか?");
  expect(requests()).toHaveLength(2);
  expect(document.activeElement).toBe(button("戻る"));
  await user.click(button("新しい版を置き換える"));
  await vi.waitFor(() => {
    expect(lastRequest()).toMatchObject({ overwrite: NEWER });
  });
});

test("Save As onto an existing file asks in the same dialog", async () => {
  vi.mocked(api.pickFileToSave).mockResolvedValue(OTHER);
  const user = await renderApp();
  await user.click(button("Save As"));
  const asked = await dialog(THERE);
  expect(within(asked).getByText(OTHER)).toBeDefined();
  expect(within(asked).queryByRole("button", { name: "ディスクの版を開き直す" })).toBeNull();
  await user.click(button("この版を置き換える"));
  expect(await screen.findByText(live(`save --overwrite ${TOKEN} ${OTHER}`, 4))).toBeDefined();
});

test("focus starts on the harmless button, stays in the dialog, and returns; Escape writes nothing", async () => {
  const user = await renderApp();
  button("Save").focus();
  await user.keyboard("{Enter}");
  const asked = await dialog(CHANGED);
  const inside = within(asked)
    .getAllByRole("button")
    .map((element) => element.textContent);
  expect(inside).toEqual(["別の場所に保存…", "ディスクの版を開き直す", "この版を置き換える", "キャンセル"]);
  expect(document.activeElement).toBe(button("別の場所に保存…"));
  await user.tab({ shift: true });
  expect(document.activeElement).toBe(button("キャンセル"));
  await user.tab();
  expect(document.activeElement).toBe(button("別の場所に保存…"));
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(document.activeElement).toBe(button("Save"));
  expect(requests()).toHaveLength(1);
});

test("reopening the version on disk asks before the unsaved edits are lost", async () => {
  const user = await renderApp();
  await user.click(button("Save"));
  await dialog(CHANGED);
  await user.click(button("ディスクの版を開き直す"));
  await dialog("保存していない編集を捨てて、開き直しますか?");
  expect(requests()).toHaveLength(1);
  expect(document.activeElement).toBe(button("戻る"));
  await user.click(button("編集を捨てて開き直す"));
  expect(await screen.findByText(live(`open ${SONG}`, 4))).toBeDefined();
});

test("closing with save that hits a conflict closes only after a real save", async () => {
  const user = await renderApp();
  askToClose();
  await user.click(await screen.findByRole("button", { name: "保存" }));
  await dialog(CHANGED);
  await user.click(button("キャンセル"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(requests().map(({ op }) => op)).toEqual(["save"]);

  askToClose();
  await user.click(await screen.findByRole("button", { name: "保存" }));
  await dialog(CHANGED);
  await user.click(button("この版を置き換える"));
  await vi.waitFor(() => {
    expect(lastRequest()).toMatchObject({ op: "quit", discard: false });
  });
  expect(requests().map(({ op }) => op)).toEqual(["save", "save", "save", "quit"]);
});

test("the dialog goes away when the document is replaced from outside", async () => {
  const user = await renderApp();
  await user.click(button("Save"));
  await dialog(CHANGED);
  external({ document: "00000000000000a1.1", path: OTHER, dirty: false }, { op: "open", path: OTHER });
  await vi.waitFor(() => {
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});
