// 機能地図 (docs/feature-map.md) の、キーの操作とダイアログの行。キーは、登録簿 (src/logic/keymap.ts) から作る。
import { expect, type Page } from "@playwright/test";
import { formatChord } from "../src/logic/keyHelp";
import { OPERATIONS } from "../src/logic/keymap";
import type { Area, Chord } from "../src/logic/keyPress";
import { open, sendsOf, takeReceived } from "./app";
import { describeControl, type Control } from "./controls";
import type { Row } from "./featureMap";
import { FIRST, type Survey } from "./mapParts";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import { LOOKING } from "./tidyShots";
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
  `${chord.meta === true ? "Meta+" : ""}${chord.alt === true ? "Alt+" : ""}${chord.shift === true ? "Shift+" : ""}${chord.key === " " ? "Space" : chord.key}`;

/** キーを押す前に、フォーカスを置く場所。ボタンの上では、Space と Enter がボタンのものになる。 */
const FOCUS: Readonly<Record<Area, { selector: string; gesture: string }>> = {
  global: { selector: "main.session", gesture: "押す" },
  grid: { selector: "main.session", gesture: "セッションにフォーカスを置いて押す" },
  track: { selector: ".column:nth-child(2) .track-name", gesture: "トラックの名前にフォーカスを置いて押す" },
  scene: { selector: ".scene-row:nth-child(2) .scene-number", gesture: "シーンの番号にフォーカスを置いて押す" },
  song: { selector: "main.song", gesture: "曲の画面にフォーカスを置いて押す" },
  roll: { selector: ".roll-grid .note", gesture: "ノートにフォーカスを置いて押す" },
  chain: { selector: ".device.open [role=slider]", gesture: "つまみにフォーカスを置いて押す" },
  clip: { selector: ".clip-sound [role=slider]", gesture: "ハンドルにフォーカスを置いて押す" },
  lane: { selector: ".lane-plot", gesture: "エンベロープの点を選んで押す" },
  line: { selector: ".song-line .lane-plot", gesture: "曲の線の点を選んで押す" },
  warp: { selector: ".marker-strip", gesture: "ワープのマーカーの帯で押す" },
  slice: { selector: ".marker-strip", gesture: "切れ目の帯で押す" },
  lfo: { selector: ".lfo-target [role=slider]", gesture: "LFO の量か始まりのつまみにフォーカスを置いて押す" },
  browser: { selector: ".sound-list", gesture: "見つけた音の一覧で押す" },
  pads: { selector: ".pad-grid", gesture: "パッドのマス目で押す" },
  dialog: { selector: "[role=alertdialog]", gesture: "ダイアログの中で押す" },
};

/** 欄を開いて、別に調べる場所。 */
const OWN = ["chain", "lane", "clip", "warp", "slice", "lfo", "browser", "pads", "song", "track"] as const;
type Own = (typeof OWN)[number];

/**
 * キーの操作。キーの登録簿 (src/logic/keymap.ts) から作る: ここに、キーを 1 つも書かない。
 * デバイスチェーンの欄の中だけのキー (`chain`) と、エンベロープの欄の中だけのキー (`lane`) は、欄を開いて調べる
 * (visual/mapChain.ts、visual/mapLane.ts)。クリップの波形のキー (`clip`) と、ワープのマーカーの帯のキー (`warp`) は visual/mapWarp.ts、切れ目の帯のキー (`slice`) は visual/mapSlice.ts、
 * LFO のつまみのキー (`lfo`) は visual/mapLfo.ts、見つけた音の一覧のキー (`browser`) は visual/mapSounds.ts、
 * 曲の画面のキー (`song`) は visual/mapSong.ts、トラックの見出しのキー (`track`) は visual/mapTracks.ts。
 * ダイアログの中だけのキーと、窓を閉じるキー (終える依頼が通ると、画面はそこで終わる) は、{@link overlaySurveys} が見る。
 */
export function keyRows(where: Own | "elsewhere"): (Control & Gesture)[] {
  return OPERATIONS.filter((operation) => operation.chords.length > 0 && operation.id !== "close").flatMap(
    (operation) => {
      const area = operation.areas.find((candidate) => candidate !== "dialog");
      if (area === undefined || (OWN.find((own) => own === area) ?? "elsewhere") !== where) return [];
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
              for (const key of first?.keys ?? []) await page.keyboard.press(key);
              await page.keyboard.press(pressOf(chord));
              for (const key of first?.reply ?? []) await page.keyboard.press(key);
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

/** 録ったテイクの一覧を、入れる先の空のスロット (右下の端) を選んでから開く。 */
const takes = (dialog: string, how: string, ...then: string[]): Overlay => ({
  open: async (page) => {
    await page.locator(".column:has(.clip)").last().locator(".clip").last().dblclick();
    await clicking("録ったテイクの一覧", ...then)(page);
  },
  stage: { dialogs: "map_takes" },
  dialog,
  how,
});

/** 音声ファイルの一覧で、使われていないファイルを調べてから。 */
const tidying = (when: string, ...then: string[]): Overlay => ({
  open: clicking(...LOOKING, ...then),
  stage: { dialogs: "tidying_due" },
  dialog: "音声ファイル",
  how: `音声ファイルの一覧で、使われていないファイルを${when}`,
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
  tidying("調べて"),
  tidying("調べ、期限の来た隔離があるのに隔離しようとして", "隔離する"),
  takes("録ったテイク", "録ったテイクの一覧で"),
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
    // いまは押せないわけを言うボタン (`aria-disabled`) は、押しても何も送らないことまで見る。
    await buttons.nth(index).click({ force: (await buttons.nth(index).getAttribute("aria-disabled")) === "true" });
    // 保存してから終える、のように、依頼が続くことがある。出そろうまで待つ。
    await page.waitForTimeout(100);
    rows.push({ ...control, gesture: `${overlay.how}クリック`, sends: await sent() });
  }
  return rows;
}
