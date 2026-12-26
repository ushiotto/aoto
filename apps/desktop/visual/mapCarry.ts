// 機能地図 (docs/feature-map.md) の、クリップを運ぶドラッグ。
import type { Locator } from "@playwright/test";
import type { Act, Gesture } from "./mapKeys";

/** クリップのあるスロット: 同じトラックの空のスロットまで運ぶ。 */
export function carryGestures(slot: Locator): Gesture[] {
  const carry =
    (option: boolean): Act =>
    async (page) => {
      await slot.hover();
      await page.mouse.down();
      if (option) await page.keyboard.down("Alt");
      await slot.locator("xpath=following-sibling::*[contains(@class, 'empty')]").first().hover({ force: true });
      await page.mouse.up();
      if (option) await page.keyboard.up("Alt");
    };
  return [
    { gesture: "空のスロットへドラッグ", act: carry(false) },
    { gesture: "⌥ を押して、空のスロットへドラッグ", act: carry(true) },
  ];
}
