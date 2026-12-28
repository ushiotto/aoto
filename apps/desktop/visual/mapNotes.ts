// 機能地図の、ピアノロールの空いたマスと、いくつものノートへの操作。
import type { Locator, Page } from "@playwright/test";
import { componentOf, type Control } from "./controls";
import type { Act, Gesture } from "./mapKeys";

/** ピアノロールのノート (機能地図用の台本のクリップは、はじめの表示で見えるところに 1 つ持つ)。 */
export const NOTE = ".roll-grid .note";

export async function centerOf(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error("部品が画面に出ていません");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2, right: box.x + box.width };
}

export const drag =
  (from: { x: number; y: number }, dx: number, dy: number): Act =>
  async (page) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(from.x + dx, from.y + dy, { steps: 2 });
    await page.mouse.up();
  };

/** クリップのノートをすべて選んで (表示範囲の外にも、もう 1 つある)、キーを押す。 */
const onEveryNote =
  (key: string): Act =>
  async (page) => {
    await page.locator(NOTE).first().focus();
    await page.keyboard.press("Meta+a");
    await page.keyboard.press(key);
  };

/** すべて選んで、見えているノートの `part` (右端か、強さの棒) を掴んで動かす。 */
const pullEvery =
  (part: string, dx: number, dy: number): Act =>
  async (page) => {
    await page.locator(NOTE).first().focus();
    await page.keyboard.press("Meta+a");
    const { x, y, right } = await centerOf(page.locator(part).first());
    await drag({ x: part === NOTE ? right - 2 : x, y }, dx, dy)(page);
  };

/** 空いたマスでの操作と、すべて選んでからのキー。 */
export async function gridRows(page: Page): Promise<(Control & Gesture)[]> {
  const grid = page.locator(".roll-grid");
  const position = { x: 8, y: 8 };
  const empty = { component: await componentOf(grid), role: "(マス目)", name: "ノートのグリッドの空いたマス" };
  const framing: Act = async (at) => {
    const { x, y } = await centerOf(grid);
    await drag({ x, y }, 40, 40)(at);
  };
  return [
    { ...empty, gesture: "クリック", act: () => grid.click({ position }) },
    { ...empty, gesture: "ダブルクリック", act: () => grid.dblclick({ position }) },
    { ...empty, gesture: "ドラッグ", act: framing },
    { ...empty, gesture: "⌘A を押し、選んだノートを ← で動かす", act: onEveryNote("ArrowLeft") },
    { ...empty, gesture: "⌘A を押し、選んだノートを ⌫ で消す", act: onEveryNote("Backspace") },
    { ...empty, gesture: "⌘A を押し、選んだノートを ⌘X で切り取る", act: onEveryNote("Meta+x") },
    { ...empty, gesture: "⌘A を押し、選んだノートの右端をドラッグ", act: pullEvery(NOTE, 100, 0) },
    { ...empty, gesture: "⌘A を押し、選んだノートの強さの棒をドラッグ", act: pullEvery(".velocity", 0, -4) },
  ];
}
