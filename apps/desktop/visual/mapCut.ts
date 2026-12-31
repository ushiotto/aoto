// 機能地図 (docs/feature-map.md) の、音から表を切る欄の行: 切る音、切り方、範囲の両端のつまみとキー、切るボタン。
import { expect, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS } from "./controls";
import { controlSurvey } from "./mapChain";
import { keyRows } from "./mapKeys";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

const GRIPS = ".cut-wave [role=slider]";

/** 欄を開き、切る音を選んで、答えが届くまで待つ。 */
const openCut = (state: Script) => async (page: Page) => {
  await open(page, state, { lenient: true, dialogs: "map_cut_table" });
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: "<track> 1 Source", exact: true }).click();
  await page.getByRole("button", { name: "音から切る…", exact: true }).click();
  await page.locator("[data-operation=table_cut_choose]").click();
  await expect(page.locator(GRIPS)).toHaveCount(2);
};

/** 範囲の端のつまみのキー。 */
const keySurvey = (state: Script): Survey => ({
  id: "table-cut-keys",
  size: 1,
  items: async (page) => {
    await openCut(state)(page);
    return keyRows("table").map(({ act, ...row }) => async () => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

export const cutSurveys = (state: Script): Survey[] => [
  controlSurvey("table-cut", openCut(state), `.table-cutter :is(${CONTROLS})`, 1),
  keySurvey(state),
];
