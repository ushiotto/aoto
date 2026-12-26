// 機能地図 (docs/feature-map.md) の、キーの操作とダイアログの行。キーは、登録簿 (src/logic/keymap.ts) から作る。
import { expect, type Page } from "@playwright/test";
import { formatChord } from "../src/logic/keyHelp";
import { OPERATIONS } from "../src/logic/keymap";
import type { Area, Chord } from "../src/logic/keyPress";
import { open, sendsOf, takeReceived } from "./app";
import { describeControl, type Control } from "./controls";
import type { Row } from "./featureMap";
import type { Survey } from "./mapParts";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import type { Script } from "./stage";

/** ショートカットの一覧のダイアログ。 */
export const SHORTCUTS = "ショートカット";
/** 窓を閉じる確認のダイアログ。 */
const UNSAVED = "保存していない変更があります";

export type Act = (page: Page) => Promise<unknown>;
export interface Gesture {
  gesture: string;
  act: Act;
}

const WINDOW = "(ウィンドウ全体)";
const KEY = "(キー)";

/** 登録簿のキーを、Playwright の書き方にする (`⇧⌘S` → `Meta+Shift+s`)。 */
const pressOf = (chord: Chord) =>
  `${chord.meta === true ? "Meta+" : ""}${chord.shift === true ? "Shift+" : ""}${chord.key === " " ? "Space" : chord.key}`;

/** キーを押す前に、フォーカスを置く場所。ボタンの上では、Space と Enter がボタンのものになる。 */
const FOCUS: Readonly<Record<Area, { selector: string; gesture: string }>> = {
  global: { selector: "main.session", gesture: "押す" },
  grid: { selector: "main.session", gesture: "セッションにフォーカスを置いて押す" },
  roll: { selector: ".roll-grid .note", gesture: "ノートにフォーカスを置いて押す" },
  chain: { selector: ".device.open [role=slider]", gesture: "つまみにフォーカスを置いて押す" },
  clip: { selector: ".clip-sound [role=slider]", gesture: "ハンドルにフォーカスを置いて押す" },
  dialog: { selector: "[role=alertdialog]", gesture: "ダイアログの中で押す" },
};

/** 押す前に要る準備: 操作の id → 先に押すキー。`gesture` は、表に出す言葉。 */
const FIRST: Readonly<Record<string, { key: string; gesture: string }>> = {
  clip_create: { key: "ArrowDown", gesture: "空のスロットを選んで押す" },
};

/**
 * キーの操作。キーの登録簿 (src/logic/keymap.ts) から作る: ここに、キーを 1 つも書かない。
 * デバイスチェーンの欄の中だけのキー (`chain`) は、欄を開いて調べる (visual/mapChain.ts)。
 * ダイアログの中だけのキーと、窓を閉じるキー (終える依頼が通ると、画面はそこで終わる) は、{@link overlaySurveys} が見る。
 */
export function keyRows(where: "chain" | "elsewhere"): (Control & Gesture)[] {
  return OPERATIONS.filter((operation) => operation.chords.length > 0 && operation.id !== "close").flatMap(
    (operation) => {
      const area = operation.areas.find((candidate) => candidate !== "dialog");
      if (area === undefined || (area === "chain") !== (where === "chain")) return [];
      const { selector, gesture } = FOCUS[area];
      const first = FIRST[operation.id];
      return [
        {
          component: WINDOW,
          role: KEY,
          name: operation.chords.map((chord) => formatChord(chord)).join(" / "),
          gesture: first?.gesture ?? gesture,
          act: async (page: Page) => {
            for (const chord of operation.chords) {
              await page.locator(selector).first().focus();
              if (first !== undefined) await page.keyboard.press(first.key);
              await page.keyboard.press(pressOf(chord));
            }
          },
        },
      ];
    },
  );
}

/** 画面の上に重なるもの (ダイアログ) の開き方。 */
interface Overlay {
  /** 開くまでの操作。 */
  open: Act;
  /** キー 1 つで開くなら、その表示 (`⌘W`)。 */
  key?: string;
  /** 開く前の状態。 */
  stage: { dirty: boolean; path: string | null } | { dialogs: keyof typeof DIALOG_SCRIPTS };
  /** 出るダイアログの名前。出ない (そのまま終える依頼が出る) なら null。 */
  dialog: string | null;
  /** 表に出す、開き方。 */
  how: string;
}

/** セッションにフォーカスを置いて、キーを押す。 */
const pressing =
  (key: string): Act =>
  async (page) => {
    await page.locator("main.session").focus();
    await page.keyboard.press(key);
  };

/** ボタンを順に押す。 */
const clicking =
  (...names: string[]): Act =>
  async (page) => {
    for (const name of names) await page.getByRole("button", { name, exact: true }).click();
  };

const SAVED = "/Users/demo/Music/song.aoto";
const closeChords = OPERATIONS.find((operation) => operation.id === "close")?.chords ?? [];
/** ダイアログの台本 (visual/scripts/dialogs.ts) の、作業が残っているファイル。 */
const SONG = "night drive.aoto";
const conflict = (dialog: string, how: string, ...then: string[]): Overlay => ({
  open: clicking("Save", ...then),
  stage: { dialogs: "conflict" },
  dialog,
  how,
});
const recovery = (dialog: string, how: string, ...then: string[]): Overlay => ({
  open: clicking(...then),
  stage: { dialogs: "recovery" },
  dialog,
  how,
});

const OVERLAYS: Overlay[] = [
  { open: pressing("Meta+/"), key: "⌘/", stage: { dirty: false, path: null }, dialog: SHORTCUTS, how: "⌘/ で開いて" },
  ...closeChords.flatMap((chord): Overlay[] => [
    {
      open: pressing(pressOf(chord)),
      key: formatChord(chord),
      stage: { dirty: false, path: SAVED },
      dialog: null,
      how: "保存していない変更が無いとき",
    },
    {
      open: pressing(pressOf(chord)),
      key: formatChord(chord),
      stage: { dirty: true, path: SAVED },
      dialog: UNSAVED,
      how: `保存していない変更があるとき ${formatChord(chord)} で開いて`,
    },
    {
      open: pressing(pressOf(chord)),
      key: formatChord(chord),
      stage: { dirty: true, path: null },
      dialog: UNSAVED,
      how: `まだ保存していないプロジェクトで ${formatChord(chord)} で開いて`,
    },
  ]),
  conflict("ファイルが、ほかで書き換えられています", "保存の競合で"),
  conflict("保存していない編集を捨てて、開き直しますか?", "保存の競合で開き直すとき", "ディスクの版を開き直す"),
  conflict("確かめているあいだに、ファイルがまた変わりました", "ファイルがまた変わったとき", "この版を置き換える"),
  conflict("新しい版を置き換えますか?", "新しい版を置き換えるとき", "この版を置き換える", "この版を置き換える…"),
  recovery("前の起動の、保存していない作業があります", "前の起動の作業が残っているとき"),
  recovery("この作業を捨てますか?", "残った作業を捨てるとき", `${SONG} の作業を捨てる`),
  recovery(
    "ファイルの中身が、作業を始めたときと違います",
    "残った作業とファイルが合わないとき",
    `${SONG} の作業を取り戻す`,
  ),
  {
    open: clicking("使えない音声ファイル 1 件"),
    stage: { dialogs: "map_sampler_missing" },
    dialog: "音声ファイル",
    how: "音声ファイルの一覧で",
  },
  recovery("作業を取り戻しました", "残った作業を取り戻したあと", `${SONG} の作業を取り戻す`, "それでも取り戻す"),
];

/** 残っている作業のしるし (「あとで」を選んだあとの、下の帯)。 */
async function markRow(page: Page, state: Script): Promise<Row> {
  await open(page, state, { lenient: true, dialogs: "recovery" });
  await clicking("あとで")(page);
  const mark = page.locator(".recovery-mark");
  const control = await describeControl(mark);
  await takeReceived(page);
  await mark.click();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  return { ...control, gesture: "前の起動の作業が残っているときクリック", sends: sendsOf(await takeReceived(page)) };
}

/** 使えない音声ファイルのしるし (下の帯)。 */
async function brokenRow(page: Page, state: Script): Promise<Row> {
  await open(page, state, { lenient: true, dialogs: "map_sampler_missing" });
  const mark = page.locator(".recovery-mark");
  const control = await describeControl(mark);
  await takeReceived(page);
  await mark.click();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  return { ...control, gesture: "使えない音声ファイルがあるときクリック", sends: sendsOf(await takeReceived(page)) };
}

/** 進んでいる仕事をやめるボタン (仕事が進んでいるあいだの、下の帯)。 */
async function jobRow(page: Page, state: Script): Promise<Row> {
  await open(page, state, { lenient: true, dialogs: "job" });
  const cancel = page.locator(".status .job button");
  const control = await describeControl(cancel);
  await takeReceived(page);
  await cancel.click();
  await expect(cancel).toBeDisabled();
  return { ...control, gesture: "仕事が進んでいるときクリック", sends: sendsOf(await takeReceived(page)) };
}

/**
 * ダイアログのボタンと、窓を閉じるキーと、残っている作業のしるしと、仕事をやめるボタン。ダイアログは、ボタン 1 つごとに画面を開き直すので、
 * 1 つを 1 組にする。表は、{@link OVERLAYS} の順に並ぶ。
 */
export function overlaySurveys(state: Script): Survey[] {
  return [
    {
      id: "dialogs",
      size: 1,
      items: (page) => Promise.resolve(OVERLAYS.map((overlay) => () => overlayRows(page, state, overlay))),
    },
    { id: "recovery-mark", size: 1, items: (page) => Promise.resolve([async () => [await markRow(page, state)]]) },
    { id: "broken-mark", size: 1, items: (page) => Promise.resolve([async () => [await brokenRow(page, state)]]) },
    { id: "job", size: 1, items: (page) => Promise.resolve([async () => [await jobRow(page, state)]]) },
  ];
}

/** `overlay` を調べる。操作のたびに、画面を開き直す (終える依頼が通ると、画面はそこで終わるので)。 */
async function overlayRows(page: Page, state: Script, overlay: Overlay): Promise<Row[]> {
  const show = async () => {
    await open(page, state, { lenient: true, ...overlay.stage });
    await takeReceived(page);
    await overlay.open(page);
  };
  const sent = async () => sendsOf(await takeReceived(page));
  await show();
  if (overlay.dialog === null) {
    await expect.poll(() => page.evaluate(() => window.aotoStage?.received.length ?? 0)).toBeGreaterThan(0);
    const gesture = `${overlay.how}押す`;
    return [{ component: WINDOW, role: KEY, name: overlay.key ?? "", gesture, sends: await sent() }];
  }
  const rows: Row[] = [];
  const buttons = page.getByRole("alertdialog", { name: overlay.dialog }).getByRole("button");
  await expect(buttons.first()).toBeVisible();
  for (let count = await buttons.count(), index = 0; index < count; index += 1) {
    if (index > 0) await show();
    const control = await describeControl(buttons.nth(index));
    // 開くまでに送ったもの (断られた保存など) は、数えない。
    await takeReceived(page);
    await buttons.nth(index).click();
    // 保存してから終える、のように、依頼が続くことがある。出そろうまで待つ。
    await page.waitForTimeout(100);
    rows.push({ ...control, gesture: `${overlay.how}クリック`, sends: await sent() });
  }
  return rows;
}
