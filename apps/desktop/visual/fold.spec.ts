// 最小の窓で、下の欄が開いて帯がたたまれても、マス目のスクロールの位置とフォーカスが動かないこと。
import { expect, test, type Page } from "@playwright/test";
import { open } from "./app";
import { DIALOG_SCRIPTS } from "./scripts/dialogs";
import { SCRIPTS } from "./scripts/index";

const at = (page: Page) =>
  page.getByRole("main").evaluate((grid) => ({
    top: grid.scrollTop,
    left: grid.scrollLeft,
    row: document.querySelector(".scene-row:nth-child(3)")?.getBoundingClientRect().top,
    focused: document.activeElement === grid,
  }));

test("folding the strips moves neither the rows of the grid nor the focus", async ({ page }) => {
  expect(DIALOG_SCRIPTS.clips.steps).toEqual([]);
  await open(page, SCRIPTS.demo, { path: null, audio: "running", dialogs: "clips" });
  const fold = page.getByRole("button", { name: "トラックの音作りのつまみ", exact: true });
  const grid = page.getByRole("main");
  await grid.evaluate((main) => {
    main.scrollTo({ left: 60, top: 26, behavior: "instant" });
    main.focus();
  });
  const before = await at(page);
  expect(before).toMatchObject({ focused: true });
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowDown");
  await expect(page.locator(".clip.selected")).toBeVisible();
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  const opened = await at(page);
  expect(opened.focused).toBe(true);
  // 手で出しても、またたたんでも、行は同じ場所にある。
  for (const expanded of ["true", "false"]) {
    await fold.click();
    await expect(fold).toHaveAttribute("aria-expanded", expanded);
    const { top, left, row } = await at(page);
    expect({ top, left, row }).toEqual({ top: opened.top, left: opened.left, row: opened.row });
  }
});
