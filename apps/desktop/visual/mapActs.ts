// 機能地図の調査で、その場の確認や書き換えの欄を通す操作。
import type { Locator } from "@playwright/test";
import type { Act, Gesture } from "./mapKeys";
import { grabAndMove } from "./pointer";

/** 消すボタン: 見出しがその場で確認 (Yes / No) に替わる。 */
export const removeGestures = (remove: Locator): Gesture[] =>
  ["Yes", "No"].map((choice) => ({
    gesture: `クリックして ${choice}`,
    act: async (page) => {
      await remove.click();
      await page.getByRole("alertdialog").getByRole("button", { name: choice, exact: true }).click();
    },
  }));

/** チェーンの名前: 行の場所に出る欄で書き換える。 */
export const renameChain =
  (name: Locator): Act =>
  async (page) => {
    await name.click();
    await page.getByRole("textbox", { name: /の新しい名前$/u }).fill("Low");
    await page.keyboard.press("Enter");
  };

/** 数の欄に書いて、確定する。 */
export const typeIn =
  (field: Locator): Act =>
  async (page) => {
    await field.fill("7");
    await page.keyboard.press("Enter");
  };

const middleOf = ({ x, y, width, height }: { x: number; y: number; width: number; height: number }) =>
  [x + width / 2, y + height / 2] as const;

/** 部品を (dx, dy) だけドラッグする。`key` を押したままにもできる。 */
export const drag =
  (element: Locator, dx: number, dy: number, key?: string): Act =>
  async (page) => {
    await element.scrollIntoViewIfNeeded();
    const box = await element.boundingBox();
    if (!box) throw new Error("部品が画面に出ていません");
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    if (key !== undefined) await page.keyboard.down(key);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 2 });
    await page.mouse.up();
    if (key !== undefined) await page.keyboard.up(key);
  };

/**
 * デバイスを、次の行の中央の、すぐ下まで引く (次がなければ、自分の)。先に一覧を動かして、行き先を真ん中に置く (一覧の終わりなら、もう
 * 下へは動かない): 端の近くへ引くと一覧が動き続け、放すまでの時間で行き先が変わる (#364)。
 */
export const pastNext =
  (grip: Locator): Act =>
  async (page) => {
    const own = grip.locator("xpath=ancestor::li[1]");
    const next = own.locator("xpath=following-sibling::li[1]");
    const target = (await next.count()) > 0 ? next : own;
    await target.evaluate((row) => {
      row.scrollIntoView({ block: "center" });
    });
    const [from, to] = [await grip.boundingBox(), await target.boundingBox()];
    if (!from || !to) throw new Error("部品が画面に出ていません");
    await grabAndMove(page, middleOf(from), { x: 0, y: to.y + to.height / 2 + 4 - middleOf(from)[1] });
    await page.mouse.up();
  };
