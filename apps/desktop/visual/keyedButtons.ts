// 人がキーを付けると押すボタン (src/logic/keyPlaces.ts の press) は、画面にあるなら、見えていること。キーを受け取るところ
// (src/hooks/useKeyboard.ts) は、CSS で隠しただけのボタンを見分けないので、そういうボタンを作らせない。
import type { Page } from "@playwright/test";
import { OPERATIONS } from "../src/logic/keymap";

const PRESSED = OPERATIONS.filter(({ press }) => press !== undefined)
  .map(({ id }) => `button[data-operation="${id}"]`)
  .join();

/** 画面にあるのに見えないボタン。無ければ空。 */
export const unseenButtons = (page: Page): Promise<string[]> =>
  page
    .locator(PRESSED)
    .evaluateAll((buttons) =>
      buttons
        .filter((button) => !button.checkVisibility({ visibilityProperty: true, opacityProperty: true }))
        .map((button) => `キーで押せるボタンが隠れている: ${button.outerHTML.slice(0, 120)}`),
    );
