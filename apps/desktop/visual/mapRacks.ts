// 機能地図 (docs/feature-map.md) の、ラックの行と、チェーンの欄の調査の入口。
import type { Page } from "@playwright/test";
import { open } from "./app";
import { CONTROLS } from "./controls";
import { controlSurvey, PANEL } from "./mapChain";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

export { chainSurveys, clipSurveys, routingSurveys, samplerSurveys } from "./mapChain";

/** ラックの調査: 見出しと、チェーンの行と道具と、消してよいかの確認。中のデバイスの部品は、ラックの外のものと同じ。 */
export function rackSurveys(state: Script): Survey[] {
  const opened = async (page: Page) => {
    await open(page, state, { lenient: true });
    await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  };
  const asking = async (page: Page) => {
    await opened(page);
    await page.getByRole("button", { name: "<track> ラック 1 を消す", exact: true }).click();
  };
  const parts = `${PANEL} :is(.rack-head, .rack-row, .chain-tools) :is(${CONTROLS})`;
  return [
    controlSurvey("chain-racks", opened, parts, 1),
    controlSurvey("chain-rack-asking", asking, `${PANEL} .confirm button`, 1),
  ];
}
