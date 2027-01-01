// 機能地図 (docs/feature-map.md) の、音を探す欄の行。部品 1 つごとに、画面を開き直す。
import { expect, type Locator, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import { keyRows } from "./mapKeys";
import type { Survey } from "./mapParts";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import type { Script } from "./stage";
import { WIDE_WINDOW } from "./windows";

/** 台本の、見るフォルダ。 */
const FOLDER = "shared";

/** 見つけた音の一覧の、はじめの行。 */
const ROW = ".sound-row >> nth=0";

async function surveyed(page: Page, element: Locator): Promise<Row[]> {
  const { name, ...control } = await describeControl(element);
  const types = control.role === "textbox";
  const chooses = control.role === "combobox";
  await takeReceived(page);
  if (types) await element.fill("kick");
  else if (chooses) await element.selectOption({ index: 1 });
  else await element.click();
  let gesture = "クリック";
  if (types) gesture = "入力";
  if (chooses) gesture = "選択";
  // 送るまでに、アプリの状態を読む。出そろうまで待つ。
  await page.waitForTimeout(100);
  // 依頼のあとに探し直すのは、画面が自分ですること。
  const sends = sendsOf(await takeReceived(page));
  return [{ ...control, name: name.replace(FOLDER, "<folder>"), gesture, sends }];
}

/** 見つけた音の一覧 1 つ: どの行を押しても同じなので、はじめの行だけを押す。 */
async function rowSurveyed(page: Page, list: Locator): Promise<Row[]> {
  const control = await describeControl(list);
  await takeReceived(page);
  await list.locator(ROW).click();
  await page.waitForTimeout(100);
  return [{ ...control, gesture: "行をクリック", sends: sendsOf(await takeReceived(page)) }];
}

/** 一覧の行を、オーディオトラックの空のスロットまで運んで離す。送るのは、選んだことによるもの (波形) と、取り込み。 */
async function rowCarried(page: Page, list: Locator): Promise<Row[]> {
  const control = await describeControl(list);
  await takeReceived(page);
  await list.locator(ROW).hover();
  await page.mouse.down();
  await page.getByRole("button", { name: "<audio> シーン1 空", exact: true }).hover({ force: true });
  await expect(page.locator(".clip.landing")).toHaveCount(1);
  await page.mouse.up();
  await page.waitForTimeout(100);
  return [
    { ...control, gesture: "行を、オーディオの空のスロットへドラッグ", sends: sendsOf(await takeReceived(page)) },
  ];
}

/** 広い窓で、一覧の行を、並んだデバイスチェーンのサンプラーまで運んで離す。 */
async function rowOntoSource(page: Page, list: Locator): Promise<Row[]> {
  await page.setViewportSize(WIDE_WINDOW);
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: "<track> 1 Source", exact: true }).click();
  const control = await describeControl(list);
  await takeReceived(page);
  await list.locator(ROW).hover();
  await page.mouse.down();
  await page.locator(".source-place").hover({ force: true });
  await expect(page.locator(".source-place.landing")).toHaveCount(1);
  await page.mouse.up();
  await page.waitForTimeout(100);
  return [
    {
      ...control,
      gesture: "行を、並んだデバイスチェーンのサンプラーかウェーブテーブルへドラッグ",
      sends: sendsOf(await takeReceived(page)),
    },
  ];
}

/** 音を探す欄を開いて出る、`selector` の部品を 1 つずつ。`chosen` なら、はじめに、一覧のはじめの音を選ぶ。 */
const survey = (
  id: string,
  state: Script,
  dialogs: keyof typeof DIALOG_SCRIPTS,
  selector: string,
  {
    chosen,
    survey: one = surveyed,
    audio = "running",
  }: { chosen?: true; survey?: typeof surveyed; audio?: "running" | "heard" } = {},
): Survey => ({
  id,
  size: 1,
  items: async (page) => {
    await open(page, state, { lenient: true, dialogs, audio });
    await page.getByRole("button", { name: "音を探す", exact: true }).click();
    if (chosen) await page.locator(ROW).click();
    const found = page.locator(selector);
    await expect(found.first()).toBeVisible();
    return Array.from({ length: await found.count() }, (_, index) => () => one(page, found.nth(index)));
  },
});

/** 一覧の中だけで効くキー。はじめの音を選んでから押す。 */
const keySurvey = (state: Script): Survey => ({
  id: "sounds-keys",
  size: 1,
  items: async (page) => {
    await open(page, state, { lenient: true, dialogs: "map_sounds" });
    await page.getByRole("button", { name: "音を探す", exact: true }).click();
    await page.locator(ROW).click();
    return keyRows("browser").map(({ act, ...row }) => async () => {
      await takeReceived(page);
      await act(page);
      await page.waitForTimeout(100);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

export const soundSurveys = (state: Script): Survey[] => [
  survey("sounds", state, "map_sounds", `section[aria-label=音を探す] :is(${CONTROLS}):not(.sound-list)`),
  survey("sounds-row", state, "map_sounds", ".sound-list", { survey: rowSurveyed }),
  survey("sounds-carry", state, "map_sounds_audio", ".sound-list", { survey: rowCarried }),
  survey("sounds-source", state, "map_sounds_sampler", ".sound-list", { survey: rowOntoSource }),
  survey("sounds-import", state, "map_sounds", "[data-operation=sound_import]", { chosen: true }),
  survey("sounds-hear", state, "map_sounds", ".found-hear button, .found-level button", { chosen: true }),
  survey("sounds-heard", state, "sounds_imported", "[data-operation=sound_stop]", { chosen: true, audio: "heard" }),
  survey("sounds-reread", state, "sounds_no_wave", "[data-operation=sound_reread]", { chosen: true }),
  keySurvey(state),
  survey("sounds-added", state, "map_sounds_added", "[data-operation=sound_scan]"),
  survey("sounds-unread", state, "sounds_unread", "[data-operation=sound_retry]"),
];
