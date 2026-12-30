// 機能地図 (docs/feature-map.md) の、オーディオクリップを切り分ける段の行: 段のボタンと、切れ目の帯と、切ったあとの知らせ。
import type { Page } from "@playwright/test";
import { dragMarker, sendsOf, takeReceived } from "./app";
import { describeControl } from "./controls";
import { controlSurvey, openClip } from "./mapChain";
import { keyRows } from "./mapKeys";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

const STRIP = ".marker-strip";

/** 切り分ける段を開き、動かせる切れ目を選ぶ。 */
const openSlices = (state: Script) => async (page: Page) => {
  await openClip(state, "map_slices", false)(page);
  await page.getByRole("button", { name: "スライス", exact: true }).click();
  await page.locator(STRIP).focus();
  await page.keyboard.press("Meta+ArrowRight");
  await page.keyboard.press("Meta+ArrowRight");
};

/** 切れ目の帯。線は画面だけのもので、何も送らない。 */
const stripSurvey = (state: Script): Survey => ({
  id: "clip-slice-strip",
  size: 1,
  items: async (page) => {
    const gestures = [
      {
        gesture: "切れ目を左右にドラッグ",
        act: async () => {
          await dragMarker(page, 20);
          await page.mouse.up();
        },
      },
      {
        gesture: "切れ目のないところを押す",
        act: () => page.locator(STRIP).click({ position: { x: 40, y: 8 } }),
      },
    ];
    await openSlices(state)(page);
    const control = await describeControl(page.locator(STRIP));
    return gestures.map(({ gesture, act }) => async () => {
      await takeReceived(page);
      await act();
      return [{ ...control, gesture, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

/** 切れ目の帯の中だけで効くキー。 */
const keySurvey = (state: Script): Survey => ({
  id: "slice-keys",
  size: 1,
  items: async (page) => {
    await openSlices(state)(page);
    return keyRows("slice").map(({ act, ...row }) => async () => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

export const sliceSurveys = (state: Script): Survey[] => [
  // 段を閉じるボタンと、切るボタンがあるので、1 つずつ開き直す。
  controlSurvey("clip-slice", openSlices(state), ".slice-door, .slice-bar :is(button, select)", 1),
  stripSurvey(state),
  controlSurvey(
    "clip-sliced",
    async (page) => {
      await openSlices(state)(page);
      await page.getByRole("button", { name: "切り分ける", exact: true }).click();
      await page.locator(".export-news").waitFor();
    },
    ".export-news button",
    1,
  ),
  keySurvey(state),
];
