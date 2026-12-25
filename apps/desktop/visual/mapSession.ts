// 機能地図 (docs/feature-map.md) の、セッションの画面 (帯・トラック・クリップ・ピアノロール・音声の設定) の行。
import type { Locator, Page } from "@playwright/test";
import { noteName } from "../src/logic/rollMath";
import { open, sendsOf, takeReceived } from "./app";
import { componentOf, CONTROLS, describeControl, REGIONS, type Control } from "./controls";
import type { Region, Row } from "./featureMap";
import { keyRows, SHORTCUTS, type Act, type Gesture } from "./mapKeys";
import { SLICE, type Survey } from "./mapParts";
import type { Script } from "./stage";

const CLIP = "<track> シーン1 <clip>";
/** 下の帯の、音声の設定の欄を開くボタン。 */
const PREFERENCES = "音声の設定";
/** 帯の、メトロノームの設定の欄を開くボタンと、開いた欄。 */
const CLICK_SETTINGS = "メトロノームの設定";
const CLICK_PANEL = ".click-panel";
/** ピアノロールの、フォローアクションの欄を開くボタンと、開いた欄。 */
const FOLLOW = "フォローアクション";
const FOLLOW_PANEL = ".follow-panel";
/** 音声の設定の欄の、MIDI の入力の面。 */
const MIDI_PANEL = ".midi-inputs";

async function centerOf(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error("部品が画面に出ていません");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2, right: box.x + box.width };
}

const drag =
  (from: { x: number; y: number }, dx: number, dy: number): Act =>
  async (page) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(from.x + dx, from.y + dy, { steps: 2 });
    await page.mouse.up();
  };

/** その部品にできる操作。 */
async function gesturesOf(element: Locator, role: string): Promise<Gesture[]> {
  if (role === "combobox") {
    const other = await element.evaluate((node) =>
      node instanceof HTMLSelectElement ? (node.selectedIndex + 1) % node.options.length : 0,
    );
    const choose = { gesture: "選択", act: () => element.selectOption({ index: other }) };
    // フォローアクションをなくすのは、決まった選択肢だけ (ほかの選択肢は、選んだものにする)。
    const clears = await element.evaluate((node) => node.closest(".follow-panel")?.querySelector("select") === node);
    return clears ? [choose, { gesture: "「なし」を選択", act: () => element.selectOption("none") }] : [choose];
  }
  if (role === "textbox") {
    // いつも出ている入力欄 (ループの範囲): 位置を書いて、Enter で確定する。
    const act: Act = async () => {
      await element.fill("3:1");
      await element.press("Enter");
    };
    return [{ gesture: "入力して Enter", act }];
  }
  const center = await centerOf(element);
  if (role === "slider") return [{ gesture: "上下にドラッグ", act: drag(center, 0, -12) }];
  const click = { gesture: "クリック", act: () => element.click() };
  const classes = await element.evaluate((node) => Array.from(node.classList));
  if (classes.includes("track-name")) return renameGestures(element);
  if (classes.includes("track-remove")) return removeGestures(element);
  // 空のスロット: 1 度押すと止めるだけで、ダブルクリックで作る。
  if (classes.includes("empty")) return [click, { gesture: "ダブルクリック", act: () => element.dblclick() }];
  if (!classes.includes("note")) return [click];
  return [
    click,
    { gesture: "ドラッグ", act: drag(center, 100, 0) },
    { gesture: "右端をドラッグ", act: drag({ x: center.right - 2, y: center.y }, 100, 0) },
  ];
}

/** 名前の入力欄を `start` で開き、入力して、`end` のキーで終える。 */
const type =
  (start: Act, end: string): Act =>
  async (page) => {
    await start(page);
    await page.getByRole("textbox", { name: /の新しい名前$/u }).fill("renamed");
    await page.keyboard.press(end);
  };

/** トラックの名前: その場で入力欄に替わる。Enter で確定、Escape でやめる。 */
function renameGestures(name: Locator): Gesture[] {
  return [
    { gesture: "ダブルクリックして入力、Enter", act: type(() => name.dblclick(), "Enter") },
    { gesture: "Enter か F2 を押して入力、Enter", act: type(() => name.press("F2"), "Enter") },
    { gesture: "ダブルクリックして入力、Escape", act: type(() => name.dblclick(), "Escape") },
  ];
}

/** トラックを消すボタン: 見出しがその場で確認 (Yes / No) に替わる。 */
function removeGestures(remove: Locator): Gesture[] {
  const answer =
    (choice: string): Act =>
    async (page) => {
      await remove.click();
      await page.getByRole("alertdialog").getByRole("button", { name: choice, exact: true }).click();
    };
  return [
    { gesture: "クリックして Yes", act: answer("Yes") },
    { gesture: "クリックして No", act: answer("No") },
  ];
}

/** 部品ではない操作 (役割を持たない場所のクリックと、キー)。 */
async function otherRows(page: Page): Promise<(Control & Gesture)[]> {
  const grid = page.locator(".roll-grid");
  return [
    {
      component: await componentOf(grid),
      role: "(マス目)",
      name: "ノートのグリッドの空いたマス",
      gesture: "クリック",
      act: () => grid.click({ position: { x: 8, y: 8 } }),
    },
    ...keyRows("elsewhere"),
  ];
}

/** 画面を開き、ピアノロールと音声の設定の欄を出す。 */
async function openSession(page: Page, state: Script) {
  // 出力チャンネルの組も選べるよう、8 チャンネルのデバイスで調べる (2 チャンネルでは、選ぶ欄が無効)。
  await open(page, state, { lenient: true, audio: "pairs" });
  await restore(page);
}

/**
 * 操作の前に、ショートカットの一覧を閉じ、ピアノロールと音声の設定の欄を開いた状態へ戻す (空のスロットを押すとピアノロールが、
 * 閉じるボタンか下の帯のボタンを押すと音声の設定の欄が閉じる)。デバイスチェーンの欄は閉じておく (visual/mapChain.ts が調べる)。
 * メトロノームの設定とフォローアクションの欄も閉じておく ({@link panelSurveys} が調べる)。部品を数えたときと同じ並びにする。
 * 何が出ているかは 1 往復で読む (操作のたびに通るので)。
 */
async function restore(page: Page) {
  const hidden = await page.evaluate(
    (selectors) => selectors.filter((selector) => document.querySelector(selector) === null),
    ["[role=alertdialog]", ".roll-bar", "section.chain", ".prefs", CLICK_PANEL, FOLLOW_PANEL, MIDI_PANEL],
  );
  if (!hidden.includes("[role=alertdialog]")) {
    await page.getByRole("alertdialog", { name: SHORTCUTS }).waitFor();
    await page.keyboard.press("Escape");
  }
  if (hidden.includes(".roll-bar")) await page.getByRole("button", { name: CLIP }).click();
  if (!hidden.includes("section.chain")) await page.getByRole("button", { name: "トラックの欄を閉じる" }).click();
  if (!hidden.includes(CLICK_PANEL)) await page.getByRole("button", { name: CLICK_SETTINGS, exact: true }).click();
  if (!hidden.includes(FOLLOW_PANEL)) await page.getByRole("button", { name: FOLLOW, exact: true }).click();
  if (!hidden.includes(MIDI_PANEL)) await page.getByRole("button", { name: "Audio", exact: true }).click();
  if (hidden.includes(".prefs")) await page.getByRole("button", { name: PREFERENCES, exact: true }).click();
}

async function perform(page: Page, control: Control, { gesture, act }: Gesture): Promise<Row> {
  await restore(page);
  await takeReceived(page);
  await act(page);
  const sends = sendsOf(await takeReceived(page));
  return { ...control, name: control.name.replaceAll(noteName(48), "<pitch>"), gesture, sends };
}

/** 1 つの状態の調べ方: 部品を 1 つずつと、部品ではない操作を 1 つずつ。 */
export function sessionSurveys(name: string, state: Script): Survey[] {
  return [
    {
      id: `${name}-controls`,
      size: SLICE,
      items: async (page) => {
        await openSession(page, state);
        const count = await page.locator(CONTROLS).count();
        return Array.from({ length: count }, (_, index) => async () => {
          await restore(page);
          const element = page.locator(CONTROLS).nth(index);
          const control = await describeControl(element);
          const rows: Row[] = [];
          for (const gesture of await gesturesOf(element, control.role))
            rows.push(await perform(page, control, gesture));
          return rows;
        });
      },
    },
    {
      id: `${name}-others`,
      size: SLICE,
      items: async (page) => {
        await openSession(page, state);
        const others = await otherRows(page);
        return others.map(({ gesture, act, ...control }) => async () => [
          await perform(page, control, { gesture, act }),
        ]);
      },
    },
  ];
}

/** `buttons` を順に押して出る欄 `panel` の、中の部品を 1 つずつ。 */
const panelSurvey = (id: string, state: Script, panel: string, buttons: readonly string[]): Survey => ({
  id,
  size: SLICE,
  items: async (page) => {
    await open(page, state, { lenient: true });
    for (const name of buttons) await page.getByRole("button", { name, exact: true }).click();
    const controls = page.locator(panel).locator(CONTROLS);
    return Array.from({ length: await controls.count() }, (_, index) => async () => {
      const element = controls.nth(index);
      const control = await describeControl(element);
      const rows: Row[] = [];
      for (const { gesture, act } of await gesturesOf(element, control.role)) {
        await takeReceived(page);
        await act(page);
        rows.push({ ...control, gesture, sends: sendsOf(await takeReceived(page)) });
      }
      return rows;
    });
  },
});

/** 開いたときだけ出る欄: メトロノームの設定と、クリップのフォローアクション。 */
export const panelSurveys = (state: Script): Survey[] => [
  panelSurvey("click-panel", state, CLICK_PANEL, [CLICK_SETTINGS]),
  panelSurvey("midi-inputs", state, MIDI_PANEL, [PREFERENCES, "MIDI"]),
  panelSurvey("follow-panel", state, FOLLOW_PANEL, [CLIP, FOLLOW]),
];

/** 画面の領域 (デバイスチェーン、メトロノームの設定、フォローアクションの欄も開いた状態)。 */
export async function regionsOf(page: Page, state: Script): Promise<Region[]> {
  await openSession(page, state);
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: CLICK_SETTINGS, exact: true }).click();
  await page.getByRole("button", { name: FOLLOW, exact: true }).click();
  const regions: Region[] = [];
  for (const element of await page.locator(REGIONS).all()) {
    regions.push({
      element: await element.evaluate((node) => [node.tagName.toLowerCase(), ...node.classList].join(".")),
      component: await componentOf(element),
    });
  }
  return regions;
}
