// 機能地図 (docs/feature-map.md) の、ダイアログのボタンと、窓を閉じるキーの行。
import { expect, type Locator, type Page } from "@playwright/test";
import { formatChord } from "../src/logic/keyHelp";
import { OPERATIONS } from "../src/logic/keymap";
import { open, sendsOf, takeReceived, type Options } from "./app";
import { describeControl } from "./controls";
import type { Row } from "./featureMap";
import { KEY, pressOf, SHORTCUTS, WINDOW, type Act } from "./mapKeys";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";
import { LOOKING } from "./tidyShots";

/** 窓を閉じる確認のダイアログ。 */
const UNSAVED = "保存していない変更があります";

/** 画面の上に重なるもの (ダイアログ) の開き方。 */
interface Overlay {
  /** 開くまでの操作。 */
  open: Act;
  /** キー 1 つで開くなら、その表示 (`⌘W`)。 */
  key?: string;
  /** 開く前の状態。 */
  stage: { dirty: boolean; path: string | null } | Required<Pick<Options, "dialogs">>;
  /** 出るダイアログの名前。出ない (そのまま終える依頼が出る) なら null。 */
  dialog: string | null;
  /** 表に出す、開き方。 */
  how: string;
  /** 調べるボタン。書かなければ、ダイアログのすべて。同じ部品がいくつも並ぶ一覧では、1 つだけを調べる。 */
  buttons?: string;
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

const CLEAN = { dirty: false, path: null };
/** ショートカットの一覧で、操作 `operation` のキーに `key` を押す。 */
const choosing =
  (operation: string, key: string): Act =>
  async (page) => {
    await page.locator(`[data-key-row="${operation}"]`).click();
    await page.keyboard.press(key);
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

/** 録ったテイクの一覧を、入れる先の空のスロット (右下の端) を選んでから開く。 */
const takesIn = (dialogs: "map_takes" | "map_takes_laps", dialog: string, how: string, ...then: string[]): Overlay => ({
  open: async (page) => {
    await page.locator(".column:has(.clip)").last().locator(".clip").last().dblclick();
    await clicking("録ったテイクの一覧", ...then)(page);
  },
  stage: { dialogs },
  dialog,
  how,
});
const takes = (dialog: string, how: string, ...then: string[]): Overlay => takesIn("map_takes", dialog, how, ...then);

/** 音声ファイルの一覧で、使われていないファイルを調べてから。 */
const tidying = (when: string, ...then: string[]): Overlay => ({
  open: clicking(...LOOKING, ...then),
  stage: { dialogs: "tidying_due" },
  dialog: "音声ファイル",
  how: `音声ファイルの一覧で、使われていないファイルを${when}`,
});

const OVERLAYS: Overlay[] = [
  {
    open: pressing("Meta+/"),
    key: "⌘/",
    stage: CLEAN,
    dialog: SHORTCUTS,
    how: "⌘/ で開いて",
    buttons: ".key-finder :is(input, select), tr:first-child [data-key-row], .dialog-buttons button",
  },
  {
    open: async (page) => {
      await pressing("Meta+/")(page);
      // 替えてあれば、「既定に戻す」も押せる。
      await choosing("save", "F5")(page);
      await choosing("save", "Meta+o")(page);
      await page.getByRole("alert").waitFor();
    },
    stage: CLEAN,
    dialog: SHORTCUTS,
    how: "ショートカットの一覧で「保存」のキーを替え、ほかの操作のキーを押して",
    buttons: ".key-panel button",
  },
  {
    open: async (page) => {
      await pressing("Meta+/")(page);
      await choosing("save", "F5")(page);
      await clicking("すべてのキーを既定に戻す…")(page);
    },
    stage: CLEAN,
    dialog: SHORTCUTS,
    how: "ショートカットの一覧で、すべてを既定に戻すとき",
    buttons: ".key-panel button",
  },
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
  tidying("調べて"),
  tidying("調べ、期限の来た隔離があるのに隔離しようとして", "隔離する"),
  takes("録ったテイク", "録ったテイクの一覧で"),
  takesIn(
    "map_takes_laps",
    "録ったテイク",
    "ループしながら録ったテイクの周を開いて",
    "2026-12-24 21:30:00 · <track> › <scene> の周",
  ),
  takes("このテイクを捨てますか?", "テイクを捨てるとき", "2026-12-24 22:30:00 · <track> › <scene> を捨てる"),
  recovery("作業を取り戻しました", "残った作業を取り戻したあと", `${SONG} の作業を取り戻す`, "それでも取り戻す"),
];

/**
 * ダイアログのボタンと、窓を閉じるキー。ダイアログは、ボタン 1 つごとに画面を開き直すので、
 * 1 つを 1 組にする。表は、{@link OVERLAYS} の順に並ぶ。
 */
export function overlaySurveys(state: Script): Survey[] {
  return [
    {
      id: "dialogs",
      size: 1,
      items: (page) => Promise.resolve(OVERLAYS.map((overlay) => () => overlayRows(page, state, overlay))),
    },
  ];
}

/** 部品を使い、どう使ったかを返す。 */
async function operate(element: Locator, role: string): Promise<string> {
  if (role === "combobox") {
    await element.selectOption({ index: 1 });
    return "選択";
  }
  if (role === "textbox") {
    await element.fill("a");
    return "入力";
  }
  // いまは押せないわけを言うボタン (`aria-disabled`) は、押しても何も送らないことまで見る。
  await element.click({ force: (await element.getAttribute("aria-disabled")) === "true" });
  return "クリック";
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
  const dialog = page.getByRole("alertdialog", { name: overlay.dialog });
  const buttons = overlay.buttons === undefined ? dialog.getByRole("button") : dialog.locator(overlay.buttons);
  await expect(buttons.first()).toBeVisible();
  for (let count = await buttons.count(), index = 0; index < count; index += 1) {
    if (index > 0) await show();
    const control = await describeControl(buttons.nth(index));
    // 開くまでに送ったもの (断られた保存など) は、数えない。
    await takeReceived(page);
    const gesture = await operate(buttons.nth(index), control.role);
    // 保存してから終える、のように、依頼が続くことがある。出そろうまで待つ。
    await page.waitForTimeout(100);
    rows.push({ ...control, gesture: `${overlay.how}${gesture}`, sends: await sent() });
  }
  return rows;
}
