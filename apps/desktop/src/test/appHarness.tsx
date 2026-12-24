// 画面全体のテストの土台。Tauri との境界 (src/api.ts) を差し替えたうえでアプリを描く。
// 使う側のテストファイルで `vi.mock(import("../api"))` を書くこと (mock はファイルごと)。
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { vi } from "vitest";
import * as api from "../api";
import { App } from "../App";
import { view } from "./fixtures";

/** アプリが返す今の状態。dispatch は中身を変えずにこれを返す。 */
export function serve(current = view()) {
  vi.mocked(api.getView).mockResolvedValue(current);
  vi.mocked(api.dispatch).mockResolvedValue(current);
  vi.mocked(api.file).mockResolvedValue(current);
  vi.mocked(api.onExternalChange).mockReturnValue(vi.fn<() => void>());
}

/** 最後に送られた Command。 */
export const sent = () => vi.mocked(api.dispatch).mock.lastCall?.[0];

export async function renderApp() {
  render(<App />);
  await screen.findByRole("heading", { name: "aoto" });
  return userEvent.setup();
}
