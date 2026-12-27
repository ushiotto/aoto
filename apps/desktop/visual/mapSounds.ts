// 機能地図 (docs/feature-map.md) の、音を探す欄の行。部品 1 つごとに、画面を開き直す。
import { expect, type Locator, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import type { Survey } from "./mapParts";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import type { Script } from "./stage";

/** 台本の、見るフォルダ。 */
const FOLDER = "shared";

async function surveyed(page: Page, element: Locator): Promise<Row[]> {
  const { name, ...control } = await describeControl(element);
  const types = control.role === "textbox";
  await takeReceived(page);
  if (types) await element.fill("kick");
  else await element.click();
  // 送るまでに、アプリの状態を読む。出そろうまで待つ。
  await page.waitForTimeout(100);
  // 依頼のあとに探し直すのは、画面が自分ですること。
  const sends = sendsOf(await takeReceived(page));
  return [{ ...control, name: name.replace(FOLDER, "<folder>"), gesture: types ? "入力" : "クリック", sends }];
}

/** 音を探す欄を開いて出る、`selector` の部品を 1 つずつ。 */
const survey = (id: string, state: Script, dialogs: keyof typeof DIALOG_SCRIPTS, selector: string): Survey => ({
  id,
  size: 1,
  items: async (page) => {
    await open(page, state, { lenient: true, dialogs });
    await page.getByRole("button", { name: "音を探す", exact: true }).click();
    const found = page.locator(selector);
    await expect(found.first()).toBeVisible();
    return Array.from({ length: await found.count() }, (_, index) => () => surveyed(page, found.nth(index)));
  },
});

export const soundSurveys = (state: Script): Survey[] => [
  survey("sounds", state, "map_sounds", `[aria-label=音を探す] .presets :is(${CONTROLS})`),
  survey("sounds-first", state, "sounds_first", "[data-operation=sound_folder_add]"),
  survey("sounds-unread", state, "sounds_unread", "[data-operation=sound_retry]"),
];
