// 機能地図 (docs/feature-map.md) の、ワープを入れたオーディオクリップの行: ワープの段と、マーカーの帯。
import type { Locator, Page } from "@playwright/test";
import { dragMarker, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl, type Control } from "./controls";
import { controlSurvey, openClip } from "./mapChain";
import { keyRows, type Gesture } from "./mapKeys";
import { gesturesOf } from "./mapSession";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

const STRIP = ".marker-strip";

/** ワープを入れたクリップを開き、真ん中のマーカーを選ぶ。 */
async function openWarp(page: Page, state: Script) {
  await openClip(state, "map_clips_warped", false)(page);
  await page.locator(STRIP).focus();
  await page.keyboard.press("Meta+ArrowRight");
  await page.keyboard.press("Meta+ArrowRight");
}

/** 波形を拡大したところ。何も送らない。 */
const openNear = (state: Script) => async (page: Page) => {
  await openClip(state, "map_clips_warped", false)(page);
  for (let at = 0; at < 2; at += 1) await page.getByRole("button", { name: "波形を拡大", exact: true }).click();
};

/** その部品にできる操作。 */
function gestures(page: Page, element: Locator, { name, role }: Control): Gesture[] | Promise<Gesture[]> {
  if (role === "listbox") {
    return [
      {
        gesture: "マーカーを左右にドラッグ",
        act: async () => {
          await dragMarker(page, 60);
          await page.mouse.up();
        },
      },
      { gesture: "マーカーのないところを押す", act: () => element.click({ position: { x: 40, y: 8 } }) },
    ];
  }
  if (role === "textbox") {
    const fill = async () => {
      await element.fill("90");
      await element.press("Enter");
    };
    return [{ gesture: "入力して Enter", act: fill }];
  }
  if (name !== "選んだマーカーの拍を打ち込む") return gesturesOf(element, role);
  const act = async () => {
    await element.click();
    await page.getByRole("textbox", { name: "選んだマーカーの新しい拍" }).fill("1.5");
    await page.keyboard.press("Enter");
  };
  return [{ gesture: "クリックして入力、Enter", act }];
}

/** ワープの段と帯の部品 1 つずつ。操作のたびに、欄を開き直す。 */
const partSurvey = (state: Script): Survey => ({
  id: "clip-warp",
  size: 2,
  items: async (page) => {
    const parts = page.locator(`.warp-bar :is(${CONTROLS}), ${STRIP}`);
    await openWarp(page, state);
    return Array.from({ length: await parts.count() }, (_, index) => async () => {
      await openWarp(page, state);
      const element = parts.nth(index);
      const control = await describeControl(element);
      const rows = [];
      for (const { gesture, act } of await gestures(page, element, control)) {
        await takeReceived(page);
        await act(page);
        rows.push({ ...control, gesture, sends: sendsOf(await takeReceived(page)) });
      }
      return rows;
    });
  },
});

/** 波形のハンドルの上 (`clip`) と、帯の中 (`warp`) だけで効くキー。 */
const keySurvey = (state: Script, where: "clip" | "warp"): Survey => ({
  id: `${where}-keys`,
  size: 1,
  items: async (page) => {
    await openClip(state, "map_clips_warped", false)(page);
    return keyRows(where).map(({ act, ...row }) => async () => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

export const warpSurveys = (state: Script): Survey[] => [
  partSurvey(state),
  // くり返さないクリップだけにある。
  controlSurvey("clip-fade-out", openClip(state, "map_clips_warped", false), ".wave-handle.fade-out", 1),
  // 拡大すると出る、見えていないものの印。
  controlSurvey("wave-beyond", openNear(state), ".wave-beyond", 1),
  keySurvey(state, "clip"),
  keySurvey(state, "warp"),
];
