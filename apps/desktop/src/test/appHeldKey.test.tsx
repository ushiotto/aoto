// 押したままのキーは、押したときのボタンの、押したときの操作しか実行しない。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { openEmptySlot, studio } from "./recordingScene";

vi.mock(import("../api"));

const button = (name: string) => screen.getByRole("button", { name });

beforeEach(() => {
  serve(view({ project: studio(false) }));
});

/** ボタンの上でキーを押し下げる。返すのは、ブラウザが、このあとボタンを押すか (既定の動きが残っているか)。 */
const down = (on: HTMLElement, key: string, repeat = false) => fireEvent.keyDown(on, { key, repeat });

test("Enter held on the button that arms a track does not go on to record", async () => {
  await renderApp();
  await openEmptySlot(false);
  const arm = button("録音の対象にする");
  arm.focus();
  expect(down(arm, "Enter")).toBe(true);
  answering(() => ({ project: studio(true), revision: 1 }));
  fireEvent.click(arm, { detail: 0 });
  await settled();
  // フォーカスは残っていて、同じところのボタンが、録音を始めるものになった。
  const record = button("録音");
  expect(document.activeElement).toBe(record);
  expect(down(record, "Enter", true)).toBe(false);
  expect(down(record, "Enter", true)).toBe(false);
  expect(requests()).toHaveLength(1);
  // 離して押し直せば、始められる。
  fireEvent.keyUp(record, { key: "Enter" });
  expect(down(record, "Enter")).toBe(true);
});

test("Space, which presses when it is let go, does not press what the button became meanwhile", async () => {
  await renderApp();
  await openEmptySlot(false);
  const arm = button("録音の対象にする");
  arm.focus();
  down(arm, " ");
  act(() => {
    external({ project: studio(true) }, { op: "show" });
  });
  const record = button("録音");
  expect(fireEvent.keyUp(record, { key: " " })).toBe(false);
  // 押し直したものは、効く。
  down(record, " ");
  expect(fireEvent.keyUp(record, { key: " " })).toBe(true);
});

test("a key held on a button that stays what it is goes on pressing it, and one held elsewhere does not start to", async () => {
  await renderApp();
  const up = button("テンポを上げる");
  up.focus();
  down(up, "Enter");
  expect(down(up, "Enter", true)).toBe(true);
  // フォーカスが、押したままのあいだに、別のボタンへ移った。
  const lower = button("テンポを下げる");
  lower.focus();
  expect(down(lower, "Enter", true)).toBe(false);
});
