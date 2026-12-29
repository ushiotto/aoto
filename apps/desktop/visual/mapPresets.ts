// 機能地図 (docs/feature-map.md) の、プリセットの欄とライブラリのフォルダの行。部品 1 つごとに、画面を開き直す。
import { expect, type Locator, type Page } from "@playwright/test";
import { open, pressAll, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import type { Survey } from "./mapParts";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import type { Press, Script } from "./stage";

const CHAIN = ["<track> のデバイスチェーン", "<track> のチェーンのプリセット"];
/** 台本の、自分のプリセット。 */
const MINE = "Mine";
const NAME = `${MINE}|(?<=aoto の ).+?(?= (?:を当てる|は当てられません|はここでは使えません))|^(?!aoto の ).+?(?= は当てられません)`;

/** 表に出す名前: プリセットの名前と、当てられない理由は、ライブラリの中身で変わる。 */
const general = (name: string) =>
  name
    .replace(new RegExp(NAME, "u"), "<preset>")
    .replace(/(?<=(?:は当てられません|はここでは使えません): ).*$/u, "<reason>");

function gestureOf(element: Locator, role: string, enabled: boolean): { gesture: string; act: () => Promise<void> } {
  if (!enabled) return { gesture: "押せない (理由が出ている)", act: () => Promise.resolve() };
  if (role !== "textbox") return { gesture: "クリック", act: () => element.click() };
  const act = async () => {
    await element.fill("New");
    await element.press("Enter");
  };
  return { gesture: "入力して Enter", act };
}

/** 部品 1 つを操作して、表の 1 行にする。 */
async function surveyed(page: Page, element: Locator): Promise<Row[]> {
  const { name, ...control } = await describeControl(element);
  const { gesture, act } = gestureOf(element, control.role, await element.isEnabled());
  await takeReceived(page);
  await act();
  // 送るまでに、アプリの状態を読む。出そろうまで待つ。
  await page.waitForTimeout(100);
  return [{ ...control, name: general(name), gesture, sends: sendsOf(await takeReceived(page)) }];
}

/** `presses` を順に押して出る、`selector` の部品を 1 つずつ。`taken` があれば、開いた欄に、そのもうある名前を打って確定しておく。 */
const survey = (
  id: string,
  state: Script,
  dialogs: keyof typeof DIALOG_SCRIPTS,
  presses: readonly Press[],
  selector: string,
  taken?: string,
): Survey => ({
  id,
  size: 1,
  items: async (page: Page) => {
    await open(page, state, { lenient: true, dialogs });
    await pressAll(page, presses);
    if (taken !== undefined) {
      await page.keyboard.type(taken);
      await page.keyboard.press("Enter");
    }
    const found = page.locator(selector);
    await expect(found.first()).toBeVisible();
    return Array.from({ length: await found.count() }, (_, index) => () => surveyed(page, found.nth(index)));
  },
});

const row = (which: string) => `.preset-row${which} :is(${CONTROLS})`;

/** デバイスの種類ごとに、開いた見出しのプリセットのボタン。 */
const openers = (state: Script): Survey => ({
  id: "preset-openers",
  size: 5,
  items: (page) =>
    Promise.resolve(
      (state.project.tracks[0]?.devices ?? []).map((_device, index) => async () => {
        await open(page, state, { lenient: true });
        await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
        await page.locator(".device-name").nth(index).click();
        return surveyed(page, page.locator(".device.open .device-presets"));
      }),
    ),
});

export function presetSurveys(state: Script): Survey[] {
  const mine = `${MINE} の名前を変える`;
  return [
    survey("preset-chain", state, "map_presets", CHAIN.slice(0, 1), ".chain-presets"),
    openers(state),
    survey(
      "presets",
      state,
      "map_presets",
      CHAIN,
      `.presets .preset-bar :is(${CONTROLS}), ${row(":nth-child(2)")}, ${row(":has([data-operation=preset_delete])")}`,
    ),
    survey(
      "presets-refused",
      state,
      "map_presets",
      ["Master のデバイスチェーン", "Master のチェーンのプリセット"],
      ".preset-row:is(.misplaced, .broken) .preset-load",
    ),
    survey("preset-save", state, "map_presets", [...CHAIN, "保存…"], ".preset-name"),
    survey("preset-rename", state, "map_presets", [...CHAIN, mine], ".preset-name"),
    survey("preset-replace", state, "map_presets", [...CHAIN, "保存…"], ".preset-ask button", MINE),
    survey("preset-delete", state, "map_presets", [...CHAIN, `${MINE} を消す`], ".preset-ask button"),
    survey(
      "presets-unread",
      state,
      "presets_unread",
      ["Bass のデバイスチェーン", "Bass のチェーンのプリセット"],
      ".presets button",
    ),
    survey("library", state, "map_presets", ["音声の設定", "Lib"], ".library-folder button"),
  ];
}
