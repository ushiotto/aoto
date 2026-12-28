// 曲の画面: 行を下までスクロールしても、目盛りの行と再生位置の線が、見えているところの全体に残る。
import { expect, test } from "@playwright/test";
import { open } from "./app";
import { SCRIPTS } from "./scripts";

test("the ruler and the playhead stay over the last rows of a long list", async ({ page }) => {
  await open(page, SCRIPTS.grid_32x32);
  await page.getByRole("button", { name: "Song", exact: true }).click();
  const rows = page.locator(".song-rows");
  const boxes = async () => {
    const [stage, head, top] = await Promise.all(
      [".song-rows", ".song-playhead", ".song-top"].map((part) => page.locator(part).boundingBox()),
    );
    if (!stage || !head || !top) throw new Error("曲の画面の部品が、描かれていません");
    return { above: head.y - stage.y, below: stage.y + stage.height - head.y - head.height, top: top.y - stage.y };
  };
  const before = await boxes();
  // 目盛りの上の 3 px は、続きがあることを示す縁。
  expect(before).toEqual({ above: 0, below: 0, top: 3 });
  await rows.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await expect(page.getByTitle("Track 32", { exact: true })).toBeVisible();
  expect(await boxes()).toEqual(before);
});

test("each page is where it was after a look at the other", async ({ page }) => {
  await open(page, SCRIPTS.grid_32x32);
  const show = (name: string) => page.getByRole("button", { name, exact: true }).click();
  const place = (box: string) => page.locator(box).evaluate((element) => [element.scrollLeft, element.scrollTop]);
  const toEnd = (box: string) =>
    page.locator(box).evaluate((element) => {
      element.scrollTo(element.scrollWidth, element.scrollHeight);
    });
  await toEnd("main.session");
  const grid = await place("main.session");
  expect(Math.min(...grid)).toBeGreaterThan(0);
  await show("Song");
  await toEnd(".song-rows");
  const rows = await place(".song-rows");
  expect(rows[1]).toBeGreaterThan(0);
  await show("Session");
  expect(await place("main.session")).toEqual(grid);
  await show("Song");
  expect(await place(".song-rows")).toEqual(rows);
  await expect(page.getByTitle("Track 32", { exact: true })).toBeVisible();
});
