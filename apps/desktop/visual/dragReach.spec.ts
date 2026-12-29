// 最小の窓で、ラックが上限まであって一覧がはみ出していても、掴んだまま端に置けば、一覧の両端まで届くこと。
import { expect, test, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { SCRIPTS } from "./scripts/index";

const topOf = (page: Page) => page.locator(".chain-list").evaluate((list) => list.scrollTop);

test("a rack held at the edge of a long list reaches its end, and comes back to its beginning", async ({ page }) => {
  await open(page, SCRIPTS.chain_racks_full, { lenient: true });
  await page.getByRole("button", { name: "Kick のデバイスチェーン", exact: true }).click();
  const list = page.locator(".chain-list");
  const room = await list.evaluate((own) => own.scrollHeight - own.clientHeight);
  expect(room).toBeGreaterThan(100);
  const box = await list.boundingBox();
  if (box === null) throw new Error("the list is not shown");
  await takeReceived(page);
  await page.getByRole("button", { name: "Kick ラック 1 を並べ替える", exact: true }).hover();
  await page.mouse.down();
  await page.mouse.move(box.x + 20, box.y + box.height - 2, { steps: 4 });
  // 端数は、画面の細かさで決まる。
  await expect.poll(async () => room - (await topOf(page))).toBeLessThan(1);
  await expect(page.locator(".chain-list.drop-last")).toBeVisible();
  await page.mouse.move(box.x + 20, box.y + 2, { steps: 4 });
  await expect.poll(() => topOf(page)).toBe(0);
  await page.mouse.move(box.x + 20, box.y + box.height - 2, { steps: 4 });
  await expect(page.locator(".chain-list.drop-last")).toBeVisible();
  await page.mouse.up();
  const [sent] = await takeReceived(page);
  expect(sent).toMatchObject({ op: "dispatch", command: { type: "rack_move" } });
});
