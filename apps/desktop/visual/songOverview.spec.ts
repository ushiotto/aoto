// 曲の全体の帯: 配置を描くところと左右がそろい、本物のブラウザでも、枠を引いたとおりに曲が動く。
import { expect, test, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts";
import { MIN_WINDOW } from "./windows";

async function openSong(page: Page) {
  await open(page, SCRIPTS.song_long);
  await page.getByRole("button", { name: "Song", exact: true }).click();
  await takeReceived(page);
}
const sides = async (page: Page, part: string) => {
  const box = await page.locator(part).first().boundingBox();
  if (box === null) throw new Error(`${part} がありません`);
  return [box.x, box.x + box.width].map((x) => Math.round(x));
};
/** 帯の左右と、配置を描くところの左右。どちらも、同じときに見る。 */
const both = (page: Page) => Promise.all([".overview-strip", ".song-lane"].map((part) => sides(page, part)));

for (const width of [MIN_WINDOW.width, 1440])
  test(`the strip stands over the lanes, ${String(width)} px wide, also beside an open pane`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await openSong(page);
    const [strip, lanes] = await both(page);
    expect(strip).toEqual(lanes);
    expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
    await page.getByRole("button", { name: "音を探す", exact: true }).click();
    // 欄が場所を取って、幅が落ち着くまで。
    await expect
      .poll(async () => {
        const [narrow, beside] = await both(page);
        return { narrower: narrow?.join() !== strip?.join(), over: narrow?.join() === beside?.join() };
      })
      .toEqual({ narrower: true, over: true });
  });

test("the strip is there from 780 px of height on", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 780 });
  await openSong(page);
  await expect(page.locator(".song-overview")).toHaveCount(1);
  await page.setViewportSize({ width: 1440, height: 779 });
  await expect(page.locator(".song-overview")).toHaveCount(0);
});

test("a real pointer pulls the frame: the song goes with it, and nothing is sent", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await openSong(page);
  await page.getByRole("button", { name: "曲を拡大" }).click();
  const [left = 0, right = 0] = await sides(page, ".overview-frame");
  const [start = 0] = await sides(page, ".overview-strip");
  const box = await page.locator(".overview-strip").boundingBox();
  const y = (box?.y ?? 0) + 14;
  await page.mouse.move((left + right) / 2, y);
  await page.mouse.down();
  await page.mouse.move(0, y, { steps: 4 });
  expect(await sides(page, ".overview-frame")).toEqual([start, start + right - left]);
  await page.mouse.up();
  await expect(page.locator(".song-bar").first()).toHaveText("1");
  expect(await takeReceived(page)).toEqual([]);
});
