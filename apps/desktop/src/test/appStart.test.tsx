// レビュー (#86): 起動のとき、いまの状態を読んでから、画面の外の変更を受け取りはじめていた。そのあいだに起きた変更は、
// どこからも届かなかった。受け取りはじめてから読む。
import { render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { App } from "../App";
import { reads, serve } from "./appHarness";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

/** 購読が成り立つのを、テストが決めた時まで止める。戻り値を呼ぶと、成り立つ。 */
function holdSubscription() {
  const held: { resolve: (stop: () => void) => void } = { resolve: () => {} };
  vi.mocked(api.onExternalChange).mockReturnValue(
    new Promise((resolve) => {
      held.resolve = resolve;
    }),
  );
  return (stop: () => void) => {
    held.resolve(stop);
  };
}

test("the window listens for outside changes before it reads the current state", async () => {
  const subscribed = holdSubscription();
  render(<App />);
  expect(api.onExternalChange).toHaveBeenCalledTimes(1);
  // 購読が成り立つまで、読まない。
  await Promise.resolve();
  expect(reads()).toBe(0);
  expect(screen.queryByRole("heading", { name: "aoto" })).toBeNull();

  subscribed(() => {});
  expect(await screen.findByRole("heading", { name: "aoto" })).toBeDefined();
  expect(reads()).toBe(1);
});

test("a window that cannot listen still reads the current state", async () => {
  vi.mocked(api.onExternalChange).mockRejectedValue(new Error("no event system"));
  render(<App />);
  expect(await screen.findByRole("heading", { name: "aoto" })).toBeDefined();
  expect(reads()).toBe(1);
});

test("a window closed before the subscription is made stops listening as soon as it is made", async () => {
  const stop = vi.fn<() => void>();
  const subscribed = holdSubscription();
  const { unmount } = render(<App />);
  unmount();
  subscribed(stop);
  await vi.waitFor(() => {
    expect(stop).toHaveBeenCalledTimes(1);
  });
  expect(reads()).toBe(0);
});
