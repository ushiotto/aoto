// 窓を閉じるとき、送り終えていない操作を待つ。待っていることを出し、送れなかった操作は数を出す (黙って捨てない)。
import { fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, askToClose, holdNextAnswer, renderApp, requests, seen, serve, strictly } from "./appHarness";
import type { Refusal, Request, View } from "../types";
import { view } from "./fixtures";

vi.mock(import("../api"));

const QUIT = { op: "quit", discard: false };

beforeEach(() => {
  serve(view({ path: "/Users/me/song.aoto" }));
});

const dialog = (name: string) => screen.findByRole("alertdialog", { name });
const quits = () => requests().filter((request) => request.op === "quit");
/** 編集は「古い」と断り、ほかは通す。 */
const refusingEdits = (request: Request): Partial<View> | Refusal =>
  request.op === "dispatch" ? { kind: "stale", message: "revision is 9" } : {};

test("requests still on their way are waited for, with a notice, before the window closes", async () => {
  answering(strictly());
  await renderApp();
  const deliver = holdNextAnswer();
  fireEvent.click(screen.getByRole("button", { name: "テンポを上げる" }));
  fireEvent.click(screen.getByRole("button", { name: "テンポを上げる" }));
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  askToClose();
  const waiting = await dialog("閉じる前に、送った操作が終わるのを待っています");
  expect(within(waiting).getByText(/残り 2 件/u)).toBeDefined();
  expect(quits()).toEqual([]);
  deliver();
  // 2 つとも送られて、通ってから、終える依頼が出る (前提は、2 つめが通ったあとの revision)。何も捨てていない。
  await vi.waitFor(() => {
    expect(requests().map((request) => request.op)).toEqual(["dispatch", "dispatch", "quit"]);
  });
  expect(quits()).toEqual([{ ...QUIT, ...seen(2) }]);
});

test("requests that could not be sent while closing are reported, and closing anyway is a choice", async () => {
  await renderApp();
  // 1 つめが「古い」と断られ、うしろの 1 つは送られない。
  answering(refusingEdits);
  const deliver = holdNextAnswer();
  fireEvent.click(screen.getByRole("button", { name: "テンポを上げる" }));
  fireEvent.click(screen.getByRole("button", { name: "テンポを上げる" }));
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  askToClose();
  await dialog("閉じる前に、送った操作が終わるのを待っています");
  deliver();
  const lost = await dialog("通らなかった操作があるので、閉じていません");
  expect(within(lost).getByText(/1 件は送っていません。1 件は断られました。/u)).toBeDefined();
  await vi.waitFor(() => {
    expect(document.activeElement).toBe(within(lost).getByRole("button", { name: "閉じない" }));
  });
  expect(quits()).toEqual([]);
  fireEvent.click(within(lost).getByRole("button", { name: "それでも閉じる" }));
  await vi.waitFor(() => {
    expect(quits()).toEqual([{ ...QUIT, ...seen() }]);
  });
});
