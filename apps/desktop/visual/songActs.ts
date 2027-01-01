// 曲の画面を、途中の状態にする手つき (visual/tour.spec.ts と songHand.spec.ts)。
import { expect, type Page } from "@playwright/test";
import { grabAndMove, takeReceived } from "./pointer";
import type { LinePull, SongAct } from "./stage";

/** 曲の画面で、目盛りか配置を引いているところか、矢印を順に押して配置を選んだところにする。 */
export async function actOnSong(page: Page, act: SongAct) {
  await page.locator("main.song").focus();
  // oxlint-disable-next-line no-await-in-loop -- キーは 1 つずつ順に押す
  for (const key of ("keys" in act ? act.keys : undefined) ?? []) await page.keyboard.press(key);
  if ("track" in act) await page.getByLabel("線のトラック", { exact: true }).selectOption(act.track);
  if ("value" in act) await page.getByLabel("線の値", { exact: true }).selectOption({ label: act.value });
  if ("panel" in act) await openLinePanel(page);
  if ("from" in act) await pullLoop(page, act);
  else if ("move" in act) await carryPlacement(page, act);
  else if (act.line) await pullLine(page, act.line);
  else await expect(page.locator(".song-chosen")).toHaveCount(1);
  expect(await takeReceived(page)).toEqual([]);
}

/** 線のトラックの欄を開く。曲と線は、狭くなった幅に、次のコマで合わせるので、それを待つ (待たないと、画像が前の幅のことがある)。 */
async function openLinePanel(page: Page) {
  const right = async (selector: string) => {
    const box = await page.locator(selector).boundingBox();
    return box === null ? Number.NaN : box.x + box.width;
  };
  await page.getByRole("button", { name: "線のトラックの欄", exact: true }).click();
  await expect(page.locator("section.chain")).toBeVisible();
  await expect
    .poll(async () => (await right(".song-line .lane-plot")) - (await right(".song-line")))
    .toBeLessThanOrEqual(0);
}

/** 曲の目盛りの `from` を掴み、`to` まで引く (幅の割合)。離さないので、何も送らない。 */
async function pullLoop(page: Page, { from, to, flag }: Extract<SongAct, { from: number }>) {
  if (flag !== undefined) {
    await page.getByRole("button", { name: flag, exact: true }).click();
    await expect(page.locator(".song-signature-panel")).toBeVisible();
  }
  const box = await page.locator(".song-ruler").boundingBox();
  if (box === null) throw new Error("曲の目盛りがありません");
  await grabAndMove(page, [box.x + box.width * from, box.y + box.height / 2], { x: box.width * (to - from), y: 0 });
  await expect(page.locator(".song-ruler.pulling")).toHaveCount(1);
}

/** 線の点を掴んで引く。離さないので、何も送らない。 */
async function pullLine(page: Page, { from: [x, y], by }: LinePull) {
  const box = await page.locator(".song-line .lane-plot").boundingBox();
  if (box === null) throw new Error("線の欄がありません");
  const move = { x: box.width * by[0], y: box.height * by[1] };
  await grabAndMove(page, [box.x + box.width * x, box.y + box.height * y], move);
  await expect(page.locator(".song-line .lane-plot.dragging")).toHaveCount(1);
}

/** 配置を掴んで引く。離さないので、何も送らない。 */
export async function carryPlacement(page: Page, { move, by, rows }: Extract<SongAct, { move: string }>) {
  const [own, lane] = await Promise.all(
    [page.locator(".song-name", { hasText: move }).first(), page.locator(".song-ruler")].map((one) =>
      one.boundingBox(),
    ),
  );
  if (!own || !lane) throw new Error("曲の配置がありません");
  const from = [own.x + own.width / 2, own.y + own.height / 2] as const;
  await grabAndMove(page, from, { x: lane.width * by, y: lane.height * rows });
  await expect(page.locator(".song-landing")).not.toHaveCount(0);
}
