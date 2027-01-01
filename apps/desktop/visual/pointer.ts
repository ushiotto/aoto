// 途中の状態にする手つきの土台: 届いた依頼を読むことと、掴んで引くこと。
import { expect, type Page } from "@playwright/test";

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

/** 運べるもの (スロットのクリップか、一覧の見つけた音) と、行き先 (スロットか、ドラムのマスか、トラックの音源の中身)。 */
export const grippable = (page: Page, from: string | { sound: string } | { pad: string } | { source: string }) => {
  if (typeof from === "string") return page.getByRole("button", { name: from, exact: true });
  if ("pad" in from) return page.getByRole("option", { name: from.pad, exact: true });
  if ("source" in from)
    return page
      .getByRole("region", { name: "デバイスチェーン" })
      .getByRole("region", { name: `${from.source} 1 Source の音` });
  return page.getByRole("option", { name: from.sound });
};

type Grippable = Parameters<typeof grippable>[1];

/** `from` を掴み、`to` の上まで運ぶ。離さないので、何も送らない。 */
export async function carry(page: Page, { from, to }: { from: Grippable; to: Grippable }) {
  await takeReceived(page);
  await grippable(page, from).hover();
  await page.mouse.down();
  await grippable(page, to).hover({ force: true });
  await expect(page.locator(".clip.lifted, .sound-row.carrying, .scene-row.dragging, .column.dragging")).toHaveCount(1);
  const place =
    ":is(.clip, .pad-cell, .source-place):is(.landing, .refused), .scene-row.drop-before, .column.drop-before";
  await expect(page.locator(place)).toHaveCount(1);
  expect(await takeReceived(page)).toEqual([]);
}

/** Finder から `names` のファイルを、`to` (スロットか、ドラムのマス) の上まで運ぶ。落とさないので、何も送らない。 */
export async function bringFiles(page: Page, { names, to }: { names: string[]; to: string | { pad: string } }) {
  await takeReceived(page);
  const box = await grippable(page, to).boundingBox();
  if (box === null) throw new Error(`行き先がありません: ${JSON.stringify(to)}`);
  const at = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const paths = names.map((name) => `/Users/demo/Music/samples/${name}`);
  await page.evaluate((drag) => window.aotoDragFile?.(drag), { type: "enter" as const, paths, at });
  await expect(page.locator(".drop-note")).toBeVisible();
  expect(await takeReceived(page)).toEqual([]);
}
