// 機能地図 (docs/feature-map.md) の、ラックの行と、チェーンの欄の調査の入口。
import type { Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS } from "./controls";
import { controlSurvey, PANEL } from "./mapChain";
import { CROSS, keyRows } from "./mapKeys";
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
      return keyRows("chain").flatMap(({ act: _act, ...row }) => {
        const cross = CROSS.get(row.name);
        if (cross === undefined) return [];
        return [
          async () => {
            await page.getByRole("button", { name: `<track> ${cross.from}`, exact: true }).focus();
            await takeReceived(page);
            await page.keyboard.press(cross.press);
            const sends = sendsOf(await takeReceived(page));
            return [{ ...row, gesture: cross.gesture, sends }];
          },
        ];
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
