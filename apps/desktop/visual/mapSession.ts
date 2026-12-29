// 機能地図 (docs/feature-map.md) の、セッションの画面 (帯・トラック・クリップ・ピアノロール・音声の設定) の行。
import type { Locator, Page } from "@playwright/test";
import { noteName } from "../src/logic/rollMath";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl, type Control } from "./controls";
import type { Row } from "./featureMap";
import { keyRows, SHORTCUTS, type Act, type Gesture } from "./mapKeys";
import { carryGestures } from "./mapCarry";
import { centerOf, drag, gridRows, NOTE } from "./mapNotes";
import { SLICE, type Survey } from "./mapParts";
import type { Script } from "./stage";

export const CLIP = "<track> シーン1 <clip>";
/** 下の帯の、音声の設定の欄を開くボタン。 */
export const PREFERENCES = "音声の設定";
/** 帯の、メトロノームの設定の欄を開くボタンと、開いた欄。 */
export const CLICK_SETTINGS = "メトロノームの設定";
export const CLICK_PANEL = ".click-panel";
/** 帯の、パンチの範囲の欄を開くボタンと、開いた欄。 */
export const PUNCH = "パンチの範囲";
export const PUNCH_PANEL = ".punch-panel";
/** ピアノロールの、フォローアクションの欄を開くボタンと、開いた欄。 */
export const FOLLOW = "フォローアクション";
export const FOLLOW_PANEL = ".follow-panel";
/** ピアノロールの、ノートをそろえる欄を開くボタンと、開いた欄。 */
export const QUANTIZE = "ノートをそろえる";
export const QUANTIZE_PANEL = ".quantize-panel";
/** ピアノロールの、エンベロープの先を選ぶ欄と、開いた欄 (visual/mapLane.ts が調べる)。 */
export const ENVELOPE = "エンベロープ";
const LANE = "section.lane";
/** 音声の設定の欄の、MIDI の入力の面。 */
export const MIDI_PANEL = ".midi-inputs";
/** 帯の音作りのつまみを、たたんでいる画面と、たたむボタン。 */
const FOLDED = ".desk.folded";
const FOLD = "トラックの音作りのつまみ";
/** 音声の設定の欄の、録音の入力の面 (面を切り替えるボタンのうしろ)。 */
export const INPUT_PANEL = ".prefs-faces ~ :is(label, .prefs-value)";
/** 音声の設定の欄の、録音のずらしの欄。 */
const OFFSET = ".prefs-value";
/** 音声の設定の欄の、ライブラリのフォルダの面。 */
const LIBRARY = ".library-folder";
/** 音声の設定の欄の、MIDI の割り当ての面。 */
export const MAP_PANEL = ".mappings";

/** 曲の画面 (visual/mapSong.ts が調べる)。 */
export const SONG = "main.song";

/** その部品にできる操作。 */
export async function gesturesOf(element: Locator, role: string): Promise<Gesture[]> {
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
    // いつも出ている入力欄 (ループの範囲、割り当ての範囲、録音のずらし): 位置か値を書いて、Enter で確定する。
    const text = await element.evaluate((node) => {
      if (node.closest(".mapping-row") !== null) return "0.5";
      return node.closest(".prefs-value") === null ? "3:1" : "64";
    });
    const act: Act = async () => {
      await element.fill(text);
      await element.press("Enter");
    };
    return [{ gesture: "入力して Enter", act }];
  }
  const center = await centerOf(element);
  if (role === "slider") return [{ gesture: "上下にドラッグ", act: drag(center, 0, -12) }];
  // 押せないときは、わけを言うだけ。
  if ((await element.getAttribute("aria-disabled")) === "true")
    return [{ gesture: "クリック (いまは押せない)", act: () => element.click({ force: true }) }];
  const click = { gesture: "クリック", act: () => element.click() };
  const classes = await element.evaluate((node) => Array.from(node.classList));
  if (classes.includes("track-name")) return renameGestures(element);
  if (classes.includes("track-remove")) return removeGestures(element);
  // 空のスロット: 1 度押すと止めるだけで、ダブルクリックで作る。
  if (classes.includes("empty")) return [click, { gesture: "ダブルクリック", act: () => element.dblclick() }];
  if (classes.includes("clip")) return [click, ...carryGestures(element)];
  if (!classes.includes("note")) return [click];
  return [
    click,
    { gesture: "ダブルクリック", act: () => element.dblclick() },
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
  return [...(await gridRows(page)), ...keyRows("elsewhere")];
}

/** 画面を開き、ピアノロールと音声の設定の欄を出す。 */
/** 操作で開くダイアログ。 */
const OPENED = new RegExp(`^(${SHORTCUTS}|音を書き出す)$`, "u");

export async function openSession(page: Page, state: Script) {
  // 出力チャンネルの組も選べるよう、8 チャンネルのデバイスで調べる (2 チャンネルでは、選ぶ欄が無効)。
  await open(page, state, { lenient: true, audio: "pairs" });
  await restore(page);
}

/**
 * 操作の前に、ショートカットの一覧を閉じ、ピアノロールと音声の設定の欄を開いた状態へ戻す (空のスロットを押すとピアノロールが、
 * 閉じるボタンか下の帯のボタンを押すと音声の設定の欄が閉じる)。デバイスチェーンの欄は閉じておく (visual/mapChain.ts が調べる)。
 * メトロノームの設定とフォローアクションとノートをそろえる欄も閉じておく (visual/mapPanels.ts が調べる)。部品を数えたときと同じ並びにする。
 * 音作りのつまみをたたんでいたら、出す (たたんだままだと、数えたときより部品が少ない)。
 * 何が出ているかは 1 往復で読む (操作のたびに通るので)。
 */
async function restore(page: Page) {
  const hidden = await page.evaluate(
    (selectors) => selectors.filter((selector) => document.querySelector(selector) === null),
    [
      "[role=alertdialog]",
      ".roll-bar",
      "section.chain",
      ".prefs",
      LANE,
      NOTE,
      CLICK_PANEL,
      PUNCH_PANEL,
      FOLLOW_PANEL,
      QUANTIZE_PANEL,
      MIDI_PANEL,
      MAP_PANEL,
      OFFSET,
      LIBRARY,
      FOLDED,
      SONG,
    ],
  );
  if (!hidden.includes("[role=alertdialog]")) {
    await page.getByRole("alertdialog", { name: OPENED }).waitFor();
    await page.keyboard.press("Escape");
  }
  if (!hidden.includes(SONG)) await page.getByRole("button", { name: "Session", exact: true }).click();
  if (hidden.includes(".roll-bar")) await page.getByRole("button", { name: CLIP }).click();
  // 表示を 1 オクターブ上げたままだと、ノートが見えず、数えたときと並びが違う。
  else if (hidden.includes(NOTE)) await page.getByRole("button", { name: "表示を 1 オクターブ下げる" }).click();
  if (!hidden.includes(LANE)) await page.getByRole("combobox", { name: ENVELOPE }).selectOption("");
  if (!hidden.includes("section.chain"))
    await page.getByRole("button", { name: /^(トラックの|マスターの|音を探す)欄を閉じる$/u }).click();
  if (!hidden.includes(PUNCH_PANEL)) await page.getByRole("button", { name: PUNCH, exact: true }).click();
  else if (!hidden.includes(CLICK_PANEL)) await page.getByRole("button", { name: CLICK_SETTINGS, exact: true }).click();
  if (!hidden.includes(FOLLOW_PANEL)) await page.getByRole("button", { name: FOLLOW, exact: true }).click();
  if (!hidden.includes(QUANTIZE_PANEL)) await page.getByRole("button", { name: QUANTIZE, exact: true }).click();
  if ([MIDI_PANEL, MAP_PANEL, OFFSET, LIBRARY].some((face) => !hidden.includes(face)))
    await page.getByRole("button", { name: "Audio", exact: true }).click();
  if (!hidden.includes(FOLDED)) await page.getByRole("button", { name: FOLD, exact: true }).click();
  if (hidden.includes(".prefs")) await page.getByRole("button", { name: PREFERENCES, exact: true }).click();
}

/** ピアノロールの、互いに打ち消すボタン。 */
const OCTAVES = ["表示を 1 オクターブ下げる", "表示を 1 オクターブ上げる"];

async function perform(page: Page, control: Control, { gesture, act }: Gesture): Promise<Row> {
  await restore(page);
  await takeReceived(page);
  await act(page);
  const sends = sendsOf(await takeReceived(page));
  // ずらした表示は、戻す: 次の部品 (別の組に分かれることもある) を、ノートの見えないグリッドで数えないように。
  const back = OCTAVES.find((name) => control.name !== name && control.name.includes("オクターブ"));
  if (back !== undefined) await page.getByRole("button", { name: back }).click();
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
