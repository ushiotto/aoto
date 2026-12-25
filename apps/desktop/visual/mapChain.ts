// 機能地図 (docs/feature-map.md) の、デバイスチェーンの欄の行。種類ごとに、つまみをすべて動かして回る。
import { expect, type Locator, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import { keyRows, sendsOf, type Act, type Gesture } from "./mapKeys";
import type { Script } from "./stage";

/** 部品を (dx, dy) だけドラッグする。`key` を押したままにもできる。 */
const drag =
  (element: Locator, dx: number, dy: number, key?: string): Act =>
  async (page) => {
    await element.scrollIntoViewIfNeeded();
    const box = await element.boundingBox();
    if (!box) throw new Error("部品が画面に出ていません");
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    if (key !== undefined) await page.keyboard.down(key);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 3 });
    await page.mouse.up();
    if (key !== undefined) await page.keyboard.up(key);
  };

/** 数のつまみ: 左右にドラッグ、打ち込み、既定値に戻す。 */
const dialGestures = (dial: Locator): Gesture[] => [
  { gesture: "左右にドラッグ", act: drag(dial, 30, 0) },
  {
    gesture: "ダブルクリックか Enter で入力、Enter",
    act: async (page) => {
      await dial.dblclick();
      await page.getByRole("textbox", { name: /の新しい値$/u }).fill("1");
      await page.keyboard.press("Enter");
    },
  },
  { gesture: "⌥ クリック", act: () => dial.click({ modifiers: ["Alt"] }) },
];

/** EQ のハンドル。 */
const handleGestures = (handle: Locator): Gesture[] => [
  { gesture: "ドラッグ", act: drag(handle, 12, -12) },
  { gesture: "⌥ を押してドラッグ", act: drag(handle, 0, -12, "Alt") },
  {
    gesture: "ホイール",
    act: async (page) => {
      await handle.hover();
      await page.mouse.wheel(0, -100);
      // ホイールの知らせは、少し遅れて届く。
      await expect.poll(() => page.evaluate(() => window.aotoStage?.received.length ?? 0)).toBeGreaterThan(0);
    },
  },
];

/** 消すボタン: 見出しがその場で確認 (Yes / No) に替わる。 */
const removeGestures = (remove: Locator): Gesture[] =>
  ["Yes", "No"].map((choice) => ({
    gesture: `クリックして ${choice}`,
    act: async (page) => {
      await remove.click();
      await page.getByRole("alertdialog").getByRole("button", { name: choice, exact: true }).click();
    },
  }));

async function gesturesOf(element: Locator, role: string): Promise<Gesture[]> {
  const classes = await element.evaluate((node) => Array.from(node.classList));
  if (classes.includes("dial")) return dialGestures(element);
  if (classes.includes("eq-handle")) return handleGestures(element);
  if (classes.includes("device-remove")) return removeGestures(element);
  if (classes.includes("device-grip")) return [{ gesture: "上下にドラッグ", act: drag(element, 0, 60) }];
  if (role === "combobox") return [{ gesture: "選択", act: () => element.selectOption({ index: 1 }) }];
  return [{ gesture: "クリック", act: () => element.click() }];
}

const PANEL = "section.chain";

/** 欄を開き、`index` 番めのデバイスのつまみを出す。 */
async function openDevice(page: Page, state: Script, index: number) {
  await open(page, state, { lenient: true });
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.locator(".device-name").nth(index).click();
}

/** `selector` に当たる部品を、順に操作して回る。 */
async function rowsIn(page: Page, selector: string): Promise<Row[]> {
  const rows: Row[] = [];
  const found = page.locator(PANEL).locator(selector);
  const count = await found.count();
  expect(count, `${selector} に当たる部品がありません`).toBeGreaterThan(0);
  for (let index = 0; index < count; index += 1) {
    const element = found.nth(index);
    const control = await describeControl(element);
    for (const { gesture, act } of await gesturesOf(element, control.role)) {
      await takeReceived(page);
      await act(page);
      rows.push({ ...control, gesture, sends: sendsOf(await takeReceived(page)) });
    }
  }
  return rows;
}

/** 欄の中だけで効くキー。 */
async function keysIn(page: Page): Promise<Row[]> {
  const rows: Row[] = [];
  for (const { act, ...row } of keyRows("chain")) {
    await takeReceived(page);
    await act(page);
    rows.push({ ...row, sends: sendsOf(await takeReceived(page)) });
  }
  return rows;
}

/**
 * 欄の調べ方を、互いに独立な組に分けたもの: 見出し (と、足す・キー)、そして、デバイスの種類ごとのつまみ。
 * `map_*` の台本のチェーンには、どの種類も 1 つずつある。結果をこの順につなぐ。
 */
export function chainSurveys(state: Script): ((page: Page) => Promise<Row[]>)[] {
  const devices = state.project.tracks[0]?.devices ?? [];
  return [
    async (page) => {
      await openDevice(page, state, 0);
      const rows = await rowsIn(page, ".device-head button, .chain-add");
      await openDevice(page, state, 1);
      const keys = await keysIn(page);
      return [...rows, ...keys, ...(await rowsIn(page, ".chain-head button"))];
    },
    ...devices.map((_device, index) => async (page: Page) => {
      await openDevice(page, state, index);
      return rowsIn(page, `.device-body :is(${CONTROLS})`);
    }),
  ];
}
