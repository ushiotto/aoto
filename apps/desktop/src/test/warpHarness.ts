// ワープの段のテストの土台: 頭・真ん中・終わりにマーカーのある、1 秒 = 2 拍の音のクリップ (ID 51)。帯は 480 px。
import { fireEvent } from "@testing-library/react";
import { vi } from "vitest";
import { settled } from "./chainHarness";
import { face, song, warped } from "./clipHarness";

export const REFS = { track: { id: 90 }, scene: { clip: 51 } };
export const WARPED = song({ warp: warped() });
export const button = (name: string) => face().getByRole<HTMLButtonElement>("button", { name });
export const box = (name: string) => face().getByRole<HTMLInputElement>("textbox", { name });
export const BARS = "鳴らす区間の小節の数";
export const TEMPO = "音のもとのテンポ (BPM)";

export function strip() {
  const found = face().getByRole("listbox", { name: "ワープのマーカー" });
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 480, 16));
  return found;
}
/** 帯の読み。 */
export const reading = () =>
  face()
    .getAllByRole("status")
    .map((each) => each.textContent)
    .find((text) => text.startsWith("マーカー"));
export async function press(x: number) {
  fireEvent.pointerDown(strip(), { clientX: x, button: 0, pointerId: 1 });
  fireEvent.pointerUp(strip(), { clientX: x, button: 0, pointerId: 1 });
  await settled();
}
