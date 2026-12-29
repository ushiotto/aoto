// 機能地図の調査で、トラックの見出しとシーンの行を触る操作。
import type { Locator } from "@playwright/test";
import { drag, removeGestures } from "./mapActs";
import type { Act, Gesture } from "./mapKeys";

export { carryGestures } from "./mapCarry";

/** 名前の入力欄を `start` で開き、入力して、`end` のキーで終える。 */
const type =
  (start: Act, end: string): Act =>
  async (page) => {
    await start(page);
    await page.getByRole("textbox", { name: /の新しい名前$/u }).fill("renamed");
    await page.keyboard.press(end);
  };

/** トラックの名前と、シーンの番号: その場で入力欄に替わる。Enter で確定、Escape でやめる。 */
function renameGestures(name: Locator): Gesture[] {
  return [
    { gesture: "ダブルクリックして入力、Enter", act: type(() => name.dblclick(), "Enter") },
    { gesture: "Enter か F2 を押して入力、Enter", act: type(() => name.press("F2"), "Enter") },
    { gesture: "ダブルクリックして入力、Escape", act: type(() => name.dblclick(), "Escape") },
  ];
}

/** シーンの番号: 名前を変えるほかに、隣の行の向こうまで引いて並べ替える (いちばん下の行は、上へ)。 */
function sceneGestures(number: Locator): Gesture[] {
  const carry: Act = async (page) => {
    const [isLast, height] = await number.evaluate((node) => {
      const row = node.closest(".scene-row");
      return [row?.nextElementSibling === null, row?.getBoundingClientRect().height ?? 0] as const;
    });
    await drag(number, 0, isLast ? -1.5 * height : 1.5 * height)(page);
  };
  return [...renameGestures(number), { gesture: "上下にドラッグ", act: carry }];
}

/** 見出しと行の部品 (`classes` を持つ `element`) を触る操作。そのどれでもなければ null。 */
export function headGestures(classes: readonly string[], element: Locator): Gesture[] | null {
  if (classes.includes("track-name")) return renameGestures(element);
  if (classes.includes("scene-number")) return sceneGestures(element);
  return classes.includes("track-remove") || classes.includes("scene-remove") ? removeGestures(element) : null;
}
