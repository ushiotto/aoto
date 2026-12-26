// コンポーネントのテストの共通の準備。Tauri (src/api.ts) は各テストが差し替える。
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { hasPointerCapture, releasePointerCapture, setPointerCapture } from "./pointerCapture";
import { scrollIntoView } from "./scrolling";

/** jsdom にはない。大きさが変わったことは、伝えない (並べた大きさは、どれも 0)。 */
class NoResize implements ResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal("ResizeObserver", NoResize);

Object.assign(Element.prototype, {
  scrollIntoView,
  setPointerCapture,
  hasPointerCapture,
  releasePointerCapture,
});

afterEach(() => {
  cleanup();
  setPointerCapture.mockClear();
  releasePointerCapture.mockClear();
});
