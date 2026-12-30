// 機能地図 (docs/feature-map.md) の、ラックの行と、チェーンの欄の調査の入口。
import type { Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS } from "./controls";
import { controlSurvey, CROSS, PANEL } from "./mapChain";
import { keyRows } from "./mapKeys";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

export { chainSurveys, clipSurveys, routingSurveys, samplerSurveys, synthSurvey } from "./mapChain";
export { trackSurvey } from "./mapTracks";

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
  const drawer = async (page: Page) => {
    await opened(page);
    await page.getByRole("button", { name: "<track> ラック 2 マクロ 1 <macro> の設定", exact: true }).click();
  };
  const parts = `${PANEL} :is(.rack-head, .macro-knobs, .rack-row, .chain-tools) :is(${CONTROLS})`;
  const crossing: Survey = {
    id: "chain-rack-keys",
    size: 1,
    items: async (page) => {
      await opened(page);
      return keyRows("chain")
        .filter(({ name }) => name === CROSS)
        .map(({ act: _act, ...row }) => async () => {
          await takeReceived(page);
          await page.getByRole("button", { name: "<track> 8 Gain", exact: true }).focus();
          await page.keyboard.press("Shift+Meta+ArrowUp");
          const sends = sendsOf(await takeReceived(page));
          return [{ ...row, gesture: "ラックの隣のデバイスにフォーカスを置いて押す", sends }];
        });
    },
  };
  return [
    crossing,
    controlSurvey("chain-racks", opened, parts, 1),
    controlSurvey("chain-rack-macro", drawer, `${PANEL} .macro-drawer :is(${CONTROLS})`, 1),
    controlSurvey("chain-rack-asking", asking, `${PANEL} .confirm button`, 1),
  ];
}
