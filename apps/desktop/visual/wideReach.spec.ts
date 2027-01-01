// 右の欄が 2 つ並びはじめる、いちばん狭い窓: トラックが 4 本、欠けずに残り、どの部品も崩れない。1 px 狭ければ、1 つずつ。
import { expect, test, type Page } from "@playwright/test";
import { WIDE_FROM } from "../src/logic/sides";
import { open } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts";
import { MIN_WINDOW, WIDE } from "./windows";

const KEPT = 4;
const PANES = ".desk > section";
const HEIGHTS = [MIN_WINDOW.height, 900];

const openBoth = async (page: Page) => {
  await page.getByRole("button", { name: "Kick のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: "音を探す", exact: true }).click();
};
/** 欠けずに見えている、トラックの列の数。シーンの列の下に入ったものは、数えない。 */
const wholeTracks = (page: Page) =>
  page.evaluate(() => {
    const grid = document.querySelector(".session")?.getBoundingClientRect();
    const scenes = document.querySelector(".scenes")?.getBoundingClientRect();
    if (!grid || !scenes) throw new Error("マス目がありません");
    return [...document.querySelectorAll(".column")].filter((column) => {
      const { left, right } = column.getBoundingClientRect();
      return left >= grid.left - 0.5 && right <= scenes.left + 0.5;
    }).length;
  });

for (const height of HEIGHTS)
  test(
    `both panes leave four whole tracks at the limit, ${String(height)} px high`,
    { tag: WIDE },
    async ({ page }) => {
      await page.setViewportSize({ width: WIDE_FROM, height });
      await open(page, SCRIPTS.demo, { lenient: true, dialogs: "sounds" });
      await openBoth(page);
      await expect(page.locator(PANES)).toHaveCount(2);
      expect(await wholeTracks(page)).toBeGreaterThanOrEqual(KEPT);
      expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
      await page.getByRole("button", { name: "Song", exact: true }).click();
      expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
    },
  );

test("one pixel less closes the pane without the focus, and the focus stays", { tag: WIDE }, async ({ page }) => {
  await page.setViewportSize({ width: WIDE_FROM, height: 900 });
  await open(page, SCRIPTS.demo, { lenient: true, dialogs: "sounds" });
  await openBoth(page);
  const device = page.getByRole("button", { name: "Kick 1 Source", exact: true });
  await device.focus();
  await page.setViewportSize({ width: WIDE_FROM - 1, height: 900 });
  await expect(page.locator(PANES)).toHaveCount(1);
  await expect(device).toBeFocused();
  await page.setViewportSize({ width: WIDE_FROM, height: 900 });
  await expect(page.locator(PANES)).toHaveCount(1);
});
