// 曲の画面を、途中の状態にする手つき (visual/tour.spec.ts)。
import { expect, type Page } from "@playwright/test";
import { grabAndMove, takeReceived } from "./pointer";

/** 曲の画面で、目盛りを引いているところか、矢印を順に押して配置を選んだところにする。 */
export async function actOnSong(page: Page, act: { from: number; to: number } | { keys: string[] }) {
  await page.locator("main.song").focus();
  // oxlint-disable-next-line no-await-in-loop -- キーは 1 つずつ順に押す
  for (const key of "keys" in act ? act.keys : []) await page.keyboard.press(key);
  if ("from" in act) await pullLoop(page, act);
  else await expect(page.locator(".song-chosen")).toHaveCount(1);
  expect(await takeReceived(page)).toEqual([]);
}

/** 曲の目盛りの `from` を掴み、`to` まで引く (幅の割合)。離さないので、何も送らない。 */
async function pullLoop(page: Page, { from, to }: { from: number; to: number }) {
  const box = await page.locator(".song-ruler").boundingBox();
  if (box === null) throw new Error("曲の目盛りがありません");
  await grabAndMove(page, [box.x + box.width * from, box.y + box.height / 2], { x: box.width * (to - from), y: 0 });
  await expect(page.locator(".song-ruler.pulling")).toHaveCount(1);
}
