// 機能地図 (docs/feature-map.md) の調査。部品を 1 つずつ実際に操作し、偽の API に届いた依頼を「送るもの」として記録する。
// 1 組が 1 つのテスト。組は、画面で数えた部品の数から決まる (mapPlan.ts)。結果は featureMap.spec.ts が 1 つの表にする。
import { test } from "@playwright/test";
import { loadPlan, savePart } from "./mapStore";
import { surveySlice } from "./mapSurveys";

const plan = loadPlan();

if (plan === undefined) {
  test("the survey is planned from the controls on the screen", () => {
    throw new Error(
      "機能地図の調査の計画がありません。画面の部品を数えられなかったなら、実行の初めに理由が出ています (visual/mapPlan.ts)。",
    );
  });
} else {
  for (const slice of plan.slices) {
    test(`survey ${slice.id} of ${slice.of}`, async ({ page }) => {
      savePart(await surveySlice(page, plan.run, slice));
    });
  }
}
