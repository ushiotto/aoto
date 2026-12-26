// 機能地図 (docs/feature-map.md) の、領域の表。
import type { Page } from "@playwright/test";
import { componentOf, REGIONS } from "./controls";
import type { Region } from "./featureMap";
import { CLICK_SETTINGS, ENVELOPE, FOLLOW, openSession } from "./mapSession";
import type { Script } from "./stage";

/** 画面の領域 (デバイスチェーン、メトロノームの設定、フォローアクション、エンベロープの欄も開いた状態)。 */
export async function regionsOf(page: Page, state: Script): Promise<Region[]> {
  await openSession(page, state);
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: CLICK_SETTINGS, exact: true }).click();
  // フォローアクションの欄は、帯のほかの部品に替わって出るので、エンベロープの先は、先に選ぶ。
  await page.getByRole("combobox", { name: ENVELOPE }).selectOption("track_mix/pan");
  await page.getByRole("button", { name: FOLLOW, exact: true }).click();
  const found = await page.locator(REGIONS).all();
  return Promise.all(
    found.map(async (element) => ({
      element: await element.evaluate((node) => [node.tagName.toLowerCase(), ...node.classList].join(".")),
      component: await componentOf(element),
    })),
  );
}
