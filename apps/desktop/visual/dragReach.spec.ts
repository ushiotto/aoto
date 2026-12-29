// 最小の窓で、ラックが上限まであって一覧がはみ出していても、掴んだまま端に置けば、一覧の両端まで届くこと。
import { expect, test, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { grabAndMove } from "./pointer";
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

/** 放した瞬間に、行き先の印の付いていた行のデバイスの ID を書き残す。いちばんうしろなら `last`、印がなければ `none`。 */
const markAtRelease = (page: Page) =>
  page.evaluate(() => {
    // oxlint-disable-next-line aoto/no-raw-drag -- 画面が気づくより先に、そのときの印を読む。引くのは画面のほう
    window.addEventListener(
      "pointerup",
      () => {
        const row = document.querySelector<HTMLElement>(".chain-list .drop-before")?.dataset["keyOwner"];
        const last = document.querySelector(".chain-list.drop-last") === null ? "none" : "last";
        document.body.dataset["mark"] = row ?? last;
      },
      { capture: true },
    );
  });

const CHAIN = (SCRIPTS.map_stopped.project.tracks[0]?.devices ?? []).map(({ id }) => id);
/** `mark` の前へ `held` を動かす依頼の位置。いまと同じところなら null。 */
function positionAt(mark: string, held: number): number | null {
  const others = CHAIN.filter((id) => id !== held);
  const at = mark === "last" ? others.length : others.indexOf(Number(mark));
  return at === CHAIN.indexOf(held) ? null : at + 1;
}

// 一覧が動いているあいだの、いつ放しても、入るのは、放したときに印の付いていたところ。
for (const wait of [0, 17, 40, 90, 160, 250, 400])
  test(`a device let go ${wait} ms after it came to the edge lands where the mark was`, async ({ page }) => {
    await open(page, SCRIPTS.map_stopped, { lenient: true });
    await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
    const list = page.locator(".chain-list");
    const held = page.getByRole("button", { name: "<track> 5 Drive を並べ替える", exact: true });
    const [box, from] = [await list.boundingBox(), await held.boundingBox()];
    if (box === null || from === null) throw new Error("the list is not shown");
    const owner = Number(await held.locator("xpath=ancestor::li[1]").getAttribute("data-key-owner"));
    await markAtRelease(page);
    await takeReceived(page);
    const [x, y] = [from.x + from.width / 2, from.y + from.height / 2];
    await grabAndMove(page, [x, y], { x: 0, y: box.y + box.height - 8 - y });
    await page.waitForTimeout(wait);
    await page.mouse.up();
    const mark = await page.evaluate(() => document.body.dataset["mark"] ?? "");
    const moves = (await takeReceived(page)).map((request) => ("command" in request ? request.command : request));
    const position = positionAt(mark, owner);
    expect(mark).not.toBe("none");
    expect(moves).toMatchObject(position === null ? [] : [{ type: "device_move", device: { id: owner }, position }]);
    test.info().annotations.push({ type: "mark", description: `${mark} at ${await topOf(page)} px` });
  });
