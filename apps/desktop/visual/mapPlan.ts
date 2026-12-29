// 機能地図の調査の計画を立てる。Playwright の globalSetup: テストを読み込む前に動くので、画面で数えた部品の数だけ、テストを作れる。
import { randomUUID } from "node:crypto";
import { chromium, type FullConfig } from "@playwright/test";
import { atOnce } from "./atOnce";
import { slicesOf } from "./mapParts";
import { savePlan } from "./mapStore";
import { SURVEYS } from "./mapSurveys";
import { DEFAULT_WINDOW } from "./windows";

/** 1 度に開くページの数。調査の数だけ一度に開くと、起動したばかりのブラウザで、どれかが時間切れになる (#356)。 */
const PAGES_AT_ONCE = 4;

export default async function planSurveys({ projects }: FullConfig) {
  const timeout = Math.max(...projects.map((project) => project.timeout));
  const browser = await chromium.launch();
  try {
    const counted = await atOnce(PAGES_AT_ONCE, SURVEYS, async (survey) => {
      const page = await browser.newPage({ viewport: DEFAULT_WINDOW });
      // テストの外なので、テストの timeout が効かない。同じ長さで諦める。
      page.setDefaultTimeout(timeout);
      const slices = slicesOf(survey, (await survey.items(page)).length);
      await page.close();
      return slices;
    });
    savePlan({ run: randomUUID(), slices: counted.flat() });
  } catch (error) {
    // ここで止めると、画面を撮る検査 (tour) まで動かず、何が壊れたかを画像で見られない。計画が無いことは mapSurvey.spec.ts が落とす。
    process.stderr.write(`機能地図の調査の計画を立てられませんでした: ${String(error)}\n`);
  } finally {
    await browser.close();
  }
}
