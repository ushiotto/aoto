// 機能地図 (docs/feature-map.md) の、ドラムのパッドの行: マス目と、選んだパッドの部品と、音を探す欄の中のマス目。
import { expect, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import { controlSurvey } from "./mapChain";
import { keyRows } from "./mapKeys";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

/** 名前の中の、マスのノート。どのマスでも同じ部品なので、表には 1 度だけ出す。 */
const NOTE = /(?<![\w<])[A-G]#?-?\d(?: <pad>)?(?!\w)/u;
const named = (survey: Survey): Survey => ({
  ...survey,
  items: async (page) =>
    (await survey.items(page)).map((item) => async () => {
      const rows = await item();
      return rows.map(({ name, ...row }) => Object.assign(row, { name: name.replace(NOTE, "<pad>") }));
    }),
});

/** パッドの欄を開く。`cell` を書けば、そのマスを選ぶ。 */
const openPads = (state: Script, cell?: string) => async (page: Page) => {
  await open(page, state, { lenient: true, dialogs: "map_pads" });
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: "<track> 1 Source", exact: true }).click();
  await expect(page.locator(".pad-grid")).toBeVisible();
  if (cell === undefined) await page.locator(".wave-shape[d^=M]").waitFor({ state: "attached" });
  else await page.getByRole("option", { name: cell, exact: true }).click();
};

/** 選んだパッドの、音を選ぶ欄を開く。 */
const openPicker = (state: Script) => async (page: Page) => {
  await openPads(state)(page);
  await page.getByRole("button", { name: "音を選ぶ…", exact: true }).click();
  await expect(page.locator(".sample-picker")).toBeVisible();
};

/** 選んだドラムのパッドが出ている、音を探す欄を開く。 */
const openFound = async (page: Page, state: Script) => {
  await open(page, state, { lenient: true, dialogs: "map_sounds_pads" });
  await page.locator("main.session").focus();
  await page.keyboard.press("ArrowRight");
  await page.getByRole("button", { name: "音を探す", exact: true }).click();
  await expect(page.locator(".pad-grid")).toBeVisible();
};
const SOUND = ".sound-row >> nth=0";

/** 見つけた音を入れる: 空のマスと、パッドのあるマスへ、運ぶかボタンで。 */
const importSurvey = (state: Script): Survey => ({
  id: "pads-import",
  size: 1,
  items: async (page) => {
    await openFound(page, state);
    const settled = async (row: Omit<Row, "sends">): Promise<Row[]> => {
      await page.waitForTimeout(100);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    };
    const byButton = async () => {
      await page.locator(SOUND).click();
      const button = page.locator(".pad-kit [data-operation=sound_import]");
      const control = await describeControl(button);
      await expect(button).toBeEnabled();
      await takeReceived(page);
      await button.click();
      return settled({ ...control, gesture: "クリック" });
    };
    const byHand = async () => {
      const control = await describeControl(page.locator(".sound-list"));
      await takeReceived(page);
      await page.locator(SOUND).hover();
      await page.mouse.down();
      await page.locator(".pad-cell.empty").first().hover({ force: true });
      await expect(page.locator(".pad-cell.landing")).toHaveCount(1);
      await page.mouse.up();
      return settled({ ...control, gesture: "行を、ドラムのパッドのマスへドラッグ" });
    };
    return [byButton, byHand];
  },
});

/** マス目の中だけで効くキー。 */
const keySurvey = (state: Script): Survey => ({
  id: "pads-keys",
  size: 4,
  items: async (page) => {
    await openPads(state)(page);
    return keyRows("pads").map(({ act, ...row }) => async () => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

const KIT = `.pad-kit :is(${CONTROLS}):not(.sample-picker *)`;
export const padSurveys = (state: Script): Survey[] =>
  [
    // ページをめくると、選んだマスが空になり、ほかのボタンが押せなくなる。1 つごとに開き直す。
    controlSurvey("pads", openPads(state), KIT, 1),
    controlSurvey("pads-empty", openPads(state, "C#1 空"), "[data-operation=pad_add]", 1),
    controlSurvey("pads-picker", openPicker(state), `.sample-picker :is(${CONTROLS})`, 1),
    controlSurvey("pads-found", (page) => openFound(page, state), ".found-pads .pad-grid", 1),
    importSurvey(state),
    keySurvey(state),
  ].map((survey) => named(survey));
