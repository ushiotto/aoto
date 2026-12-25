// 機能地図 (docs/feature-map.md) の、キーの操作とダイアログの行。キーは、登録簿 (src/logic/keymap.ts) から作る。
import { expect, type Page } from "@playwright/test";
import { formatChord } from "../src/logic/keyHelp";
import { OPERATIONS } from "../src/logic/keymap";
import type { Area, Chord } from "../src/logic/keyPress";
import { open, takeReceived } from "./app";
import { describeControl, type Control } from "./controls";
import type { Row } from "./featureMap";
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
  dialog: { selector: "[role=alertdialog]", gesture: "ダイアログの中で押す" },
};

/**
 * キーの操作。キーの登録簿 (src/logic/keymap.ts) から作る: ここに、キーを 1 つも書かない。
 * ダイアログの中だけのキーと、窓を閉じるキー (終える依頼が通ると、画面はそこで終わる) は、{@link overlayRows} が見る。
 */
export function keyRows(): (Control & Gesture)[] {
  return OPERATIONS.filter((operation) => operation.chords.length > 0 && operation.id !== "close").flatMap(
    (operation) => {
      const area = operation.areas.find((candidate) => candidate !== "dialog");
      if (area === undefined) return [];
      const { selector, gesture } = FOCUS[area];
      return [
        {
          component: WINDOW,
          role: KEY,
          name: operation.chords.map((chord) => formatChord(chord)).join(" / "),
          gesture,
          act: async (page: Page) => {
            for (const chord of operation.chords) {
              await page.locator(selector).first().focus();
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
  /** 開くキー (Playwright の書き方) と、その表示 (`⌘W`)。 */
  press: string;
  key: string;
  /** 開く前の状態。 */
  stage: { dirty: boolean; path: string | null };
  /** 出るダイアログの名前。出ない (そのまま終える依頼が出る) なら null。 */
  dialog: string | null;
  /** 表に出す、開き方。 */
  how: string;
}

const SAVED = "/Users/demo/Music/song.aoto";
const closeChords = OPERATIONS.find((operation) => operation.id === "close")?.chords ?? [];
const OVERLAYS: Overlay[] = [
  { press: "Meta+/", key: "⌘/", stage: { dirty: false, path: null }, dialog: SHORTCUTS, how: "⌘/ で開いて" },
  ...closeChords.flatMap((chord): Overlay[] => [
    {
      press: pressOf(chord),
      key: formatChord(chord),
      stage: { dirty: false, path: SAVED },
      dialog: null,
      how: "保存していない変更が無いとき",
    },
    {
      press: pressOf(chord),
      key: formatChord(chord),
      stage: { dirty: true, path: SAVED },
      dialog: UNSAVED,
      how: `保存していない変更があるとき ${formatChord(chord)} で開いて`,
    },
    {
      press: pressOf(chord),
      key: formatChord(chord),
      stage: { dirty: true, path: null },
      dialog: UNSAVED,
      how: `まだ保存していないプロジェクトで ${formatChord(chord)} で開いて`,
    },
  ]),
];

/**
 * ダイアログのボタンと、窓を閉じるキー。操作のたびに、画面を開き直す (終える依頼が通ると、画面はそこで終わるので)。
 */
export async function overlayRows(page: Page, state: Script): Promise<Row[]> {
  const rows: Row[] = [];
  const show = async ({ press, stage }: Overlay) => {
    await open(page, state, { lenient: true, ...stage });
    await takeReceived(page);
    await page.locator("main.session").focus();
    await page.keyboard.press(press);
  };
  const sent = async () =>
    (await takeReceived(page)).map((request) => (request.op === "dispatch" ? request.command.type : request.op));
  for (const overlay of OVERLAYS) {
    await show(overlay);
    if (overlay.dialog === null) {
      await expect.poll(() => page.evaluate(() => window.aotoStage?.received.length ?? 0)).toBeGreaterThan(0);
      rows.push({
        component: WINDOW,
        role: KEY,
        name: overlay.key,
        gesture: `${overlay.how}押す`,
        sends: await sent(),
      });
      continue;
    }
    const buttons = page.getByRole("alertdialog", { name: overlay.dialog }).getByRole("button");
    await expect(buttons.first()).toBeVisible();
    const count = await buttons.count();
    for (let index = 0; index < count; index += 1) {
      if (index > 0) await show(overlay);
      const control = await describeControl(buttons.nth(index));
      await buttons.nth(index).click();
      // 保存してから終える、のように、依頼が続くことがある。出そろうまで待つ。
      await page.waitForTimeout(100);
      rows.push({ ...control, gesture: `${overlay.how}クリック`, sends: await sent() });
    }
  }
  return rows;
}
