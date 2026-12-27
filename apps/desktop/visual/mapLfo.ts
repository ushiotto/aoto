// 機能地図 (docs/feature-map.md) の、トラックの LFO の段の行。操作のたびに、欄を開き直す。
import { expect, type Locator, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl, type Control } from "./controls";
import { drag } from "./mapChain";
import { keyRows, type Gesture } from "./mapKeys";
import type { Survey } from "./mapParts";
import { gesturesOf } from "./mapSession";
import type { Script } from "./stage";

/** 先の名前 (`LFO 1 が 4 Filter Cutoff を動かす量` の `4 Filter Cutoff`)。 */
const TARGET = /(?<=^LFO \d+ (?:が|から)) .+ (?=を(?:動かす量|外す)$)/u;
const STRIP = ".lfos";

async function openStrip(page: Page, state: Script) {
  await open(page, state, { lenient: true });
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await expect(page.locator(STRIP)).toBeVisible();
}

const type = (page: Page, text: string) => async () => {
  await page.locator(`${STRIP} input:focus`).fill(text);
  await page.keyboard.press("Enter");
};

/** その部品にできる操作。 */
function gestures(page: Page, element: Locator, { name, role }: Control): Gesture[] | Promise<Gesture[]> {
  if (role === "slider")
    return [
      { gesture: "左右にドラッグ", act: drag(element, 30, 0) },
      {
        gesture: "ダブルクリックか Enter で入力、Enter",
        act: async () => {
          await element.dblclick();
          await type(page, "12")();
        },
      },
    ];
  if (role === "textbox")
    return [
      {
        gesture: "入力して Enter",
        act: async () => {
          await element.focus();
          await type(page, "7")();
        },
      },
    ];
  if (name.endsWith("の速さ"))
    return [
      { gesture: "選択", act: () => element.selectOption("1/8T") },
      {
        gesture: "「Hz で…」を選んで入力、Enter",
        act: async () => {
          await element.selectOption("hz");
          await type(page, "0.5")();
        },
      },
    ];
  if (name.endsWith("つまみを押して選ぶ"))
    return [
      {
        gesture: "クリックして、つまみを押す",
        act: async () => {
          await element.click();
          await page.locator(".pickable").first().click();
        },
      },
    ];
  if (name.endsWith("の先を選ぶ")) return [{ gesture: "選択", act: () => element.selectOption({ index: 1 }) }];
  return gesturesOf(element, role);
}

const partSurvey = (state: Script): Survey => ({
  id: "lfos",
  size: 2,
  items: async (page) => {
    await openStrip(page, state);
    const parts = page.locator(STRIP).locator(CONTROLS);
    return Array.from({ length: await parts.count() }, (_, index) => async () => {
      const rows = [];
      await openStrip(page, state);
      const described = await describeControl(parts.nth(index));
      const control = { ...described, name: described.name.replace(TARGET, " <target> ") };
      for (const { gesture, act } of await gestures(page, parts.nth(index), control)) {
        await openStrip(page, state);
        await takeReceived(page);
        await act(page);
        rows.push({ ...control, gesture, sends: sendsOf(await takeReceived(page)) });
      }
      return rows;
    });
  },
});

/** 量と始まりのつまみの上だけで効くキー。 */
const keySurvey = (state: Script): Survey => ({
  id: "lfo-keys",
  size: 1,
  items: async (page) => {
    await openStrip(page, state);
    return keyRows("lfo").map(({ act, ...row }) => async () => {
      await openStrip(page, state);
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

/** 先を選んでいるあいだだけ出る、終えるボタン。 */
const endSurvey = (state: Script): Survey => ({
  id: "lfo-map-end",
  size: 1,
  items: async (page) => {
    await openStrip(page, state);
    return [
      async () => {
        await openStrip(page, state);
        await page.locator(`${STRIP} button`, { hasText: "Map" }).click();
        const end = page.locator(`${STRIP} button`);
        const control = await describeControl(end);
        await takeReceived(page);
        await end.click();
        await expect(page.locator(".pickable")).toHaveCount(0);
        return [{ ...control, gesture: "クリック", sends: sendsOf(await takeReceived(page)) }];
      },
    ];
  },
});

export const lfoSurveys = (state: Script): Survey[] => [partSurvey(state), endSurvey(state), keySurvey(state)];
