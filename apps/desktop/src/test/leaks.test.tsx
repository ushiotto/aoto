// 残ったものを数える仕組み (src/test/leaks.ts) そのもの。片づけ忘れを直に作れないので、片づける前の画面が数えられることで確かめる。
import { cleanup, renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { useAfter } from "../hooks/useAfter";
import { useJobWatch } from "../hooks/useJobWatch";
import type { Job } from "../types";
import { renderApp, serve } from "./appHarness";
import { leftovers } from "./leaks";

vi.mock(import("../api"));

const JOB: Job = { id: "1", kind: "import", state: "running", done_bytes: 0 };

test("what the screen has started is counted until it is put away", async () => {
  serve();
  await renderApp();
  const started = leftovers().join("\n");
  expect(started).toContain("onExternalChange の購読");
  expect(started).toMatch(/keydown のリスナー \(src\/hooks\/useKeyboard\.ts:\d+\)/u);
  cleanup();
  await vi.waitFor(() => {
    expect(leftovers()).toEqual([]);
  });
});

test("an interval is counted until it is cleared", () => {
  const { unmount } = renderHook(() => {
    useJobWatch(JOB, vi.fn<() => void>());
  });
  expect(leftovers()).toEqual([expect.stringMatching(/^setInterval \(src\/hooks\/useJobWatch\.ts:\d+\)$/u)]);
  unmount();
  expect(leftovers()).toEqual([]);
});

test("a wait ends with the screen, and none begins after it", () => {
  const run = vi.fn<() => void>();
  const { result, unmount } = renderHook(() => useAfter());
  const after = result.current;
  after(1000, run);
  const cancel = after(1000, run);
  expect(leftovers()).toHaveLength(2);
  cancel();
  expect(leftovers()).toHaveLength(1);
  unmount();
  expect(leftovers()).toEqual([]);
  after(0, run)();
  expect(leftovers()).toEqual([]);
});
