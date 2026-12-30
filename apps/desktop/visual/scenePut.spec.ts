// シーンの行の、鳴らすボタンと、曲の終わりに置くボタン。どんなに長い名前でも、どちらも押せて、取り違えない。
import { expect, test, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { SCRIPTS } from "./scripts";

/** 行ごとの、2 つのボタンの場所。 */
const rows = (page: Page) =>
  page.locator(".scene-row").evaluateAll((all) =>
    all.map((row) => {
      const [launch, put] = [".scene", ".scene-put"].map((one) => row.querySelector(one)?.getBoundingClientRect());
      if (launch === undefined || put === undefined) throw new Error("ボタンが 2 つありません");
      return {
        widths: [launch.width, put.width],
        apart: put.left - launch.right,
        even: launch.top === put.top && launch.height === put.height,
        inside: put.right <= innerWidth,
      };
    }),
  );

test("with the longest names both buttons of a scene stay whole and apart", async ({ page }) => {
  await open(page, SCRIPTS.long_names, { lenient: true });
  const all = await rows(page);
  expect(all.length).toBeGreaterThan(1);
  for (const { widths, apart, even, inside } of all) {
    expect([even, inside]).toEqual([true, true]);
    expect(apart).toBeGreaterThanOrEqual(2);
    // 鳴らすほうが、ずっと大きい。置くほうも、押せる幅がある。
    expect(widths[1]).toBeGreaterThanOrEqual(24);
    expect(widths[0]).toBeGreaterThan(2 * (widths[1] ?? 0));
  }
});

test("a scene name of the usual length is whole in the smallest window", async ({ page }) => {
  await open(page, SCRIPTS.long_names, { lenient: true });
  const name = page.locator(".scene-row .scene .fit").first();
  for (const text of ["Break 2", "ブレイク"]) {
    // 見た目だけを替える: 台本に、この名前のシーンはない。
    const cut = await name.evaluate((node, own) => {
      node.textContent = own;
      return node.scrollWidth - node.clientWidth;
    }, text);
    expect(cut, text).toBeLessThanOrEqual(0);
  }
});

test("the field for a new name keeps the height of the row and stays inside it", async ({ page }) => {
  await open(page, SCRIPTS.long_names, { lenient: true });
  await takeReceived(page);
  const row = page.locator(".scene-row").first();
  const before = await row.boundingBox();
  await row.locator(".scene-number").dblclick();
  const field = await page.getByRole("textbox", { name: /の新しい名前$/u }).boundingBox();
  expect(await row.boundingBox()).toEqual(before);
  if (before === null || field === null) throw new Error("行か欄が、画面に出ていません");
  expect(field.width).toBeGreaterThan(100);
  expect(field.x + field.width).toBeLessThanOrEqual(before.x + before.width + 0.5);
  expect(field.height).toBeLessThanOrEqual(before.height + 0.5);
  expect(JSON.stringify(await takeReceived(page))).not.toContain("scene");
});

test("putting a scene into the song sends one request, launches nothing and moves nothing", async ({ page }) => {
  await open(page, SCRIPTS.demo, { lenient: true });
  await takeReceived(page);
  const put = page.getByRole("button", { name: /^曲の終わりに .* を置く$/u }).nth(1);
  await put.click();
  const sent = await takeReceived(page);
  expect(sent).toHaveLength(1);
  expect(JSON.stringify(sent)).toContain('"arrange_scene"');
  await expect(put).toBeFocused();
  await expect(page.locator("main.session")).toBeVisible();
});

test("the bar of an open clip keeps all its buttons inside the smallest window", async ({ page }) => {
  await open(page, SCRIPTS.long_names, { lenient: true });
  await page.locator(".clip:not(.empty)").first().click();
  const bar = page.locator(".roll-bar");
  await expect(bar.getByRole("button", { name: "クリップ削除" })).toBeVisible();
  const outside = await bar
    .getByRole("button")
    .evaluateAll((all) =>
      all.filter((one) => one.getBoundingClientRect().right > innerWidth - 8).map((one) => one.textContent),
    );
  expect(outside).toEqual([]);
});

test("the follow action of a scene keeps every part inside the smallest window, with the longest names", async ({
  page,
}, testInfo) => {
  await open(page, SCRIPTS.long_names, { lenient: true });
  await page
    .getByRole("button", { name: "ブレイクのあとの長い長いビルドアップ のフォローアクション", exact: true })
    .click();
  const panel = page.locator(".scene-follow-panel");
  await expect(panel.getByRole("combobox")).toHaveCount(3);
  await expect(panel.getByRole("button")).toHaveCount(5);
  await page.screenshot({ path: testInfo.outputPath("panel.png") });
  const found = await panel
    .locator("select, button, strong")
    .evaluateAll((all) =>
      all.map((one) => one.getBoundingClientRect()).map(({ left, right, top, width }) => ({ left, right, top, width })),
    );
  const parts = found.toSorted((a, b) => a.left - b.left);
  expect(parts.at(-1)?.right).toBeLessThanOrEqual(1000 - 8);
  // 1 行のまま、重ならず、つぶれない。
  expect(parts.filter(({ right }, index) => right > (parts[index + 1]?.left ?? 1000))).toEqual([]);
  expect(parts.filter(({ width }) => width < 20)).toEqual([]);
  expect(Math.max(...parts.map(({ top }) => top)) - Math.min(...parts.map(({ top }) => top))).toBeLessThan(12);
});
