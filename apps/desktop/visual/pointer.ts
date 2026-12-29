// 途中の状態にする手つきの土台: 届いた依頼を読むことと、掴んで引くこと。
import type { Page } from "@playwright/test";

/** 画面から届いた依頼を取り出し、記録を空にする。 */
export function takeReceived(page: Page) {
  return page.evaluate(() => window.aotoStage?.received.splice(0) ?? []);
}

/** `at` を掴み、離さずに `by` だけ動かす (px)。 */
export async function grabAndMove(page: Page, [x, y]: readonly [number, number], by: { x: number; y: number }) {
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + by.x, y + by.y, { steps: 2 });
}

/** 運べるもの (スロットのクリップか、一覧の見つけた音) と、行き先 (スロットか、ドラムのマス)。 */
export const grippable = (page: Page, from: string | { sound: string } | { pad: string }) => {
  if (typeof from === "string") return page.getByRole("button", { name: from, exact: true });
  if ("pad" in from) return page.getByRole("option", { name: from.pad, exact: true });
  return page.getByRole("option", { name: from.sound });
};
