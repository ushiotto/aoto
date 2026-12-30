// 切り分ける段が、狭い窓でも、いちばん長い文字のまま 1 行に収まり、どのボタンにも手が届くこと。
import { expect, test, type Page } from "@playwright/test";
import { open, pressAll } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts/index";
import { MIN_WINDOW } from "./windows";

// 狭い窓だけ詰めているので、詰めなくなる境目のすぐ上がいちばん厳しい。
const WIDTHS = [MIN_WINDOW.width, 1_100, 1_199, 1_200, 1_240, 1_280, 1_320];

/** 切れ目が多すぎるところ。 */
async function openMany(page: Page) {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "slices_many" });
  await page.locator("main.session").focus();
  // はじめの 1 度は、左上のスロットを選ぶ。
  for (let at = 0; at < 7; at += 1) await page.keyboard.press("ArrowRight");
  await pressAll(page, ["スライス", { list: "拍ごとに切る間隔", option: "4 拍" }]);
  await expect(page.locator(".slice-bar").getByText("115 枚")).toBeVisible();
}

for (const { what, refused } of [
  { what: "the longest reading", refused: false },
  { what: "a refusal", refused: true },
]) {
  test(`the slicing row fits at every width with too many slices and ${what}`, async ({ page }) => {
    await openMany(page);
    const row = page.locator(".slice-bar");
    if (refused) {
      // 台本に無い依頼なので、長い理由で断られる。引いてある線は残る。
      await pressAll(page, ["打音"]);
      await expect(row.getByRole("alert")).toContainText("依頼");
    } else {
      await page.getByRole("listbox", { name: "切れ目" }).focus();
      await page.keyboard.press("Meta+ArrowLeft");
      await expect(row.getByText("115 枚め")).toBeVisible();
    }
    const over: string[] = [];
    for (const width of WIDTHS) {
      await page.setViewportSize({ width, height: MIN_WINDOW.height });
      const found = await row.evaluate((bar) => {
        const parts = [...bar.children].map((part) => part.getBoundingClientRect());
        const isOver = parts.some(({ left }, at) => left < (parts[at - 1]?.right ?? 0));
        // どう減らすかは、省かずに言う。
        const advice = [...bar.querySelectorAll(".error")].at(-1);
        const isCut = advice === undefined || advice.scrollWidth > advice.clientWidth;
        const right = Math.ceil(Math.max(...parts.map((part) => part.right)));
        return { isOver, isCut, right, room: Math.ceil(bar.getBoundingClientRect().right) };
      });
      if (found.isOver || found.isCut || found.right > found.room) over.push(`${width}px: ${JSON.stringify(found)}`);
    }
    expect(over).toEqual([]);
    await page.setViewportSize(MIN_WINDOW);
    for (const control of await row.locator("button:enabled, select").all()) await control.click({ trial: true });
    expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
  });
}

test("the clip that was made opens where its notes are, in the smallest window", async ({ page }) => {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "slices" });
  await page.locator("main.session").focus();
  for (let at = 0; at < 7; at += 1) await page.keyboard.press("ArrowRight");
  await pressAll(page, ["スライス", "切り分ける"]);
  await expect(page.locator(".export-news")).toBeVisible();
  const notes = page.locator(".roll .note");
  await expect(notes.first()).toBeVisible();
  for (const note of await notes.all()) await expect(note).toBeInViewport({ ratio: 1 });
});
