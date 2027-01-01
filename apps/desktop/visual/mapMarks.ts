// 機能地図 (docs/feature-map.md) の、下の帯のしるしとボタンの行。その状態のときだけ出る。
import { expect, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { describeControl } from "./controls";
import type { Row } from "./featureMap";
import { controlSurvey } from "./mapChain";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

/** 残っている作業のしるし (「あとで」を選んだあとの、下の帯)。 */
async function markRow(page: Page, state: Script): Promise<Row> {
  await open(page, state, { lenient: true, dialogs: "recovery" });
  await page.getByRole("button", { name: "あとで", exact: true }).click();
  const mark = page.locator(".recovery-mark");
  const control = await describeControl(mark);
  await takeReceived(page);
  await mark.click();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  return { ...control, gesture: "前の起動の作業が残っているときクリック", sends: sendsOf(await takeReceived(page)) };
}

/** 使えない音声ファイルのしるし (下の帯)。 */
async function brokenRow(page: Page, state: Script): Promise<Row> {
  await open(page, state, { lenient: true, dialogs: "map_sampler_missing" });
  const mark = page.locator(".recovery-mark");
  const control = await describeControl(mark);
  await takeReceived(page);
  await mark.click();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  return { ...control, gesture: "使えない音声ファイルがあるときクリック", sends: sendsOf(await takeReceived(page)) };
}

/** 写せなかった音声ファイルの帯のボタン。 */
const behindSurvey = (state: Script): Survey =>
  controlSurvey(
    "left-behind",
    async (page) => {
      await open(page, state, { lenient: true, dialogs: "left_behind" });
      await page.getByRole("button", { name: "Save As", exact: true }).click();
      await expect(page.locator(".export-news")).toBeVisible();
    },
    ".export-news button",
    1,
  );

/** 進んでいる仕事をやめるボタン (仕事が進んでいるあいだの、下の帯)。 */
async function jobRow(page: Page, state: Script): Promise<Row> {
  await open(page, state, { lenient: true, dialogs: "job" });
  const cancel = page.locator(".status .job button");
  const control = await describeControl(cancel);
  await takeReceived(page);
  await cancel.click();
  await expect(cancel).toBeDisabled();
  return { ...control, gesture: "仕事が進んでいるときクリック", sends: sendsOf(await takeReceived(page)) };
}

/** 長びいている保存をやめるボタン (1 秒で済まなかった保存が書いているあいだの、下の帯)。 */
async function savingRow(page: Page, state: Script): Promise<Row> {
  await open(page, state, { lenient: true, dialogs: "saving" });
  const cancel = page.locator(".status .job button");
  const control = await describeControl(cancel);
  await takeReceived(page);
  await cancel.click();
  await expect(cancel).toBeHidden();
  return { ...control, gesture: "保存が長びいているときクリック", sends: sendsOf(await takeReceived(page)) };
}

/** 下の帯のしるしとボタン。どれも、画面を開き直して 1 つずつ。 */
export const markSurveys = (state: Script): Survey[] => [
  { id: "recovery-mark", size: 1, items: (page) => Promise.resolve([async () => [await markRow(page, state)]]) },
  { id: "broken-mark", size: 1, items: (page) => Promise.resolve([async () => [await brokenRow(page, state)]]) },
  { id: "job", size: 1, items: (page) => Promise.resolve([async () => [await jobRow(page, state)]]) },
  { id: "saving", size: 1, items: (page) => Promise.resolve([async () => [await savingRow(page, state)]]) },
  behindSurvey(state),
];
