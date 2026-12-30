// トラックの列を、掴んだままマス目の左右の端に置けば、一覧の両端まで届き、入る場所の印が、両端でも見えること。
import { expect, test, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { SCRIPTS } from "./scripts/index";

const grid = (page: Page) => page.locator("main.session");
const leftOf = (page: Page) => grid(page).evaluate((own) => own.scrollLeft);
/** 入る場所の印が、画面に出ているか: 印の付く列の端が、シーンの列にもマス目の外にも隠れていない。 */
const markShown = (page: Page) =>
  page.evaluate(() => {
    const [column, session] = [".column.drop-before, .column.drop-after", "main.session"].map((one) =>
      document.querySelector(one),
    );
    const covered = document.querySelector(".column.scenes")?.getBoundingClientRect().left ?? 0;
    const [box, frame] = [column?.getBoundingClientRect(), session?.getBoundingClientRect()];
    if (!box || !frame) return "no mark";
    const width = 4;
    const inside = column?.previousElementSibling === null;
    const left =
      column?.classList.contains("drop-after") === true ? box.right - width : box.left - (inside ? 0 : width);
    return left >= frame.left - 0.5 && left + width <= covered + 0.5 ? "shown" : `hidden: ${left}`;
  });

test("a track held at an edge of the grid reaches both ends, and the mark is seen there", async ({ page }) => {
  await open(page, SCRIPTS.many_tracks);
  const tracks = SCRIPTS.many_tracks.project.tracks;
  const room = await grid(page).evaluate((own) => own.scrollWidth - own.clientWidth);
  expect(room).toBeGreaterThan(100);
  const box = await grid(page).boundingBox();
  const scenes = await page.locator(".column.scenes").boundingBox();
  if (box === null || scenes === null) throw new Error("the grid is not shown");
  await takeReceived(page);
  const y = box.y + 15;
  await page.locator(".tracks .track-name").nth(1).hover();
  await page.mouse.down();
  await page.mouse.move(scenes.x - 2, y, { steps: 4 });
  await expect.poll(async () => room - (await leftOf(page))).toBeLessThan(1);
  await expect(page.locator(".column.drop-after")).toHaveCount(1);
  expect(await markShown(page)).toBe("shown");
  await page.mouse.move(box.x + 2, y, { steps: 4 });
  await expect.poll(() => leftOf(page)).toBe(0);
  await expect(page.locator(".column.drop-before:first-child")).toHaveCount(1);
  expect(await markShown(page)).toBe("shown");
  await page.mouse.up();
  expect(await takeReceived(page)).toMatchObject([
    { op: "dispatch", command: { type: "track_move", track: { id: tracks[1]?.id }, position: 1 } },
  ]);
});
