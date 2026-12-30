// 最小の窓でエンベロープの欄を開いても、波形のハンドルがどれも、スクロールしないで掴めること (#216)。
import { expect, test } from "@playwright/test";
import { open, showLane } from "./app";
import { SCRIPTS } from "./scripts/index";

test("with a lane open, every handle of the wave is in sight and takes the pointer without scrolling", async ({
  page,
}) => {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "clips" });
  await page.locator("main.session").focus();
  // はじめの 1 度は、左上のスロットを選ぶ。
  for (let at = 0; at < 7; at += 1) await page.keyboard.press("ArrowRight");
  await showLane(page, { target: "音量" });
  const handles = await page.locator(".wave-handle:not(.away)").evaluateAll((all) =>
    all.map((handle) => {
      const { left, right, top, bottom } = handle.getBoundingClientRect();
      const [x, y] = [(left + right) / 2, (top + bottom) / 2];
      // 両端の行まで、自分のもの (窓の外でも、ほかのハンドルや帯の下でもない)。
      const own = [top + 2, y, bottom - 2].every((at) => document.elementFromPoint(x, at) === handle);
      return `${handle.getAttribute("aria-label") ?? ""}: ${own ? "掴める" : "掴めない"}`;
    }),
  );
  expect(handles).toHaveLength(7);
  expect(handles.filter((one) => !one.endsWith("掴める"))).toEqual([]);
  expect(await page.locator(".roll").evaluate((roll) => roll.scrollTop)).toBe(0);
});
