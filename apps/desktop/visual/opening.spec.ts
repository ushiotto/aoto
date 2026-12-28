// クリップを開いて、中身があとから届いても、マス目は跳ねず、選んだスロットは隠れないこと。
import { setTimeout as wait } from "node:timers/promises";
import { expect, test, type Page } from "@playwright/test";
import { open } from "./app";
import { SCRIPTS } from "./scripts/index";
import { DEFAULT_WINDOW, MIN_WINDOW } from "./windows";

/** 中身の答えを遅らせる時間。0 でも、答えは次の番に届く (本物のアプリは、いつもこう)。 */
const DELAYS = [0, 150];

/** マス目の高さが変わるたびに、書きとめる。 */
const watchHeights = (page: Page) =>
  page.getByRole("main").evaluateHandle((grid) => {
    const heights: number[] = [];
    new ResizeObserver(() => {
      heights.push(grid.clientHeight);
    }).observe(grid);
    return heights;
  });
/** 選んだスロットの下の端が、下にとどまる帯より上に見えている。 */
const isSeen = (page: Page) =>
  page.locator(".clip.selected").evaluate((slot) => {
    const { left, top, bottom, width } = slot.getBoundingClientRect();
    return [top + 2, bottom - 2].every((y) => slot.contains(document.elementFromPoint(left + width / 2, y)));
  });

const OPENING = DELAYS.flatMap((readMs) => [MIN_WINDOW, DEFAULT_WINDOW].map((size) => ({ readMs, size })));
for (const { readMs, size } of OPENING)
  test(`the grid gives room once and keeps the chosen slot in sight (${readMs} ms, ${size.width} px)`, async ({
    page,
  }) => {
    await page.setViewportSize(size);
    await page.exposeFunction("aotoHoldRead", () => wait(readMs));
    await open(page, SCRIPTS.launching);
    await page.getByRole("button", { name: "Lead シーン1 空", exact: true }).click();
    const heights = await watchHeights(page);
    await page.getByRole("button", { name: "Bass シーン4 Sub Only", exact: true }).click();
    await expect(page.locator(".roll-bar").getByText("Bass › Sub Only")).toBeVisible();
    expect(await isSeen(page)).toBe(true);
    await page.getByRole("button", { name: "Kick シーン3 Kick Dist", exact: true }).click();
    await expect(page.locator(".roll-bar").getByText("Kick › Kick Dist")).toBeVisible();
    expect(await isSeen(page)).toBe(true);
    // はじめの高さと、欄が開いた高さだけ。次のクリップに替えても、変わらない。
    expect(await heights.jsonValue()).toHaveLength(2);
  });
