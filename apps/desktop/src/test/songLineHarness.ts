// 曲の画面の下の、線の欄のテストの土台。
import { act, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { View } from "../types";
import { answering, renderApp, serve } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { view } from "./fixtures";
import { lineApp, lined } from "./songLineRole";

export const panel = () => screen.queryByRole("region", { name: /の、曲の線$/u });
export const inPanel = () => within(screen.getByRole("region", { name: /の、曲の線$/u }));
export const plot = () => inPanel().getByRole("listbox");
export const song = () => screen.getByRole("main", { name: "曲" });
export const picked = (name: "線のトラック" | "線の値") =>
  inPanel().getByRole<HTMLSelectElement>("combobox", { name }).selectedOptions[0]?.textContent;

/** 曲の画面を開いて、フォーカスを置いたところ。 */
export async function openSong(whole = lined(), change: Partial<View> = {}) {
  serve(view({ project: whole, ...change }));
  answering(lineApp(whole));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Song" }));
  await settled();
  act(() => {
    song().focus();
  });
  return user;
}

/** 線の欄を、キーで開いたところ。絵は 800 × 80 px (32 拍、1 拍 = 25 px)。 */
export async function openLine(whole = lined(), change: Partial<View> = {}) {
  const user = await openSong(whole, change);
  await user.keyboard("a");
  await settled();
  measured();
  vi.mocked(api.execute).mockClear();
  return user;
}
export function measured() {
  vi.spyOn(plot(), "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 800, 80));
}
/** `name` の行の、左から `x` px を押す。 */
export async function pressRow(name: string, x: number) {
  const list = screen.getByRole("list", { name: new RegExp(`^${name} の曲`, "u") });
  down(list, x);
  up(list, x);
  await settled();
  return list;
}
export async function pull(from: readonly [number, number], to: readonly [number, number]) {
  down(plot(), ...from);
  move(plot(), ...to);
  up(plot(), ...to);
  await settled();
}
