// コンポーネントのテストの共通の準備。Tauri (src/api.ts) は各テストが差し替える。
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

// jsdom にはポインターキャプチャが無い。ドラッグのテストでは呼ばれることだけが要る。
Element.prototype.setPointerCapture = vi.fn<Element["setPointerCapture"]>();

afterEach(cleanup);
