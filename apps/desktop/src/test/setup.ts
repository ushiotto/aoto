// コンポーネントのテストの共通の準備。Tauri (src/api.ts) は各テストが差し替える。
import { cleanup } from "@testing-library/react";
import { afterEach, expect, vi } from "vitest";
import { forgetLeaks, leftovers, watchLeaks } from "./leaks";
import { hasPointerCapture, releasePointerCapture, setPointerCapture } from "./pointerCapture";
import { scrollIntoView } from "./scrolling";
import { lowWindow } from "./lowWindow";

/** jsdom にはない。大きさが変わったことは、伝えない (並べた大きさは、どれも 0)。 */
class NoResize implements ResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal("ResizeObserver", NoResize);
vi.stubGlobal("matchMedia", lowWindow.query);

Object.assign(Element.prototype, {
  scrollIntoView,
  setPointerCapture,
  hasPointerCapture,
  releasePointerCapture,
});

watchLeaks();
const { setImmediate: soon } = globalThis;

afterEach(async () => {
  cleanup();
  // 購読は、始めた答えが届いてからやめる。
  await new Promise((resolve) => {
    soon(resolve);
  });
  const left = leftovers();
  forgetLeaks();
  lowWindow.set(false);
  setPointerCapture.mockClear();
  releasePointerCapture.mockClear();
  expect(
    left,
    "画面を片づけたのに、残っています。effect の後始末でやめる (待つだけなら src/hooks/useAfter.ts)。",
  ).toEqual([]);
});
