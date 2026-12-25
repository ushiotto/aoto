// コンポーネントのテストの共通の準備。Tauri (src/api.ts) は各テストが差し替える。
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";
import { hasPointerCapture, releasePointerCapture, setPointerCapture } from "./pointerCapture";

Object.assign(Element.prototype, { setPointerCapture, hasPointerCapture, releasePointerCapture });

afterEach(() => {
  cleanup();
  setPointerCapture.mockClear();
  releasePointerCapture.mockClear();
});
