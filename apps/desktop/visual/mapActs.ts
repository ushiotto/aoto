// 機能地図の調査で、その場の確認や書き換えの欄を通す操作。
import type { Locator } from "@playwright/test";
import type { Act, Gesture } from "./mapKeys";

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
