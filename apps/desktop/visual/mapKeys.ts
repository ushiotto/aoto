// 機能地図 (docs/feature-map.md) の、キーの操作の行。ダイアログの行は visual/mapOverlays.ts。キーは、登録簿 (src/logic/keymap.ts) から作る。
import type { Page } from "@playwright/test";
import { formatChord } from "../src/logic/keyHelp";
import { OPERATIONS } from "../src/logic/keymap";
import type { Area, Chord } from "../src/logic/keyPress";
import { takeReceived } from "./app";
import type { Control } from "./controls";
import { firstOf } from "./mapParts";

/** ショートカットの一覧のダイアログ。 */
export const SHORTCUTS = "ショートカット";

export type Act = (page: Page) => Promise<unknown>;
export interface Gesture {
  gesture: string;
  act: Act;
}

export const WINDOW = "(ウィンドウ全体)";
export const KEY = "(キー)";

/** 登録簿のキーを、Playwright の書き方にする (`⇧⌘S` → `Meta+Shift+s`)。 */
export const pressOf = (chord: Chord) =>
  `${chord.meta === true ? "Meta+" : ""}${chord.alt === true ? "Alt+" : ""}${chord.shift === true ? "Shift+" : ""}${chord.key === " " ? "Space" : chord.key}`;

/** キーを押す前に、フォーカスを置く場所。ボタンの上では、Space と Enter がボタンのものになる。 */
const FOCUS: Readonly<Record<Area, { selector: string; gesture: string }>> = {
  global: { selector: "main.session", gesture: "押す" },
  grid: { selector: "main.session", gesture: "セッションにフォーカスを置いて押す" },
  track: { selector: ".column:nth-child(2) .track-name", gesture: "トラックの名前にフォーカスを置いて押す" },
  scene: { selector: ".scene-row:nth-child(2) .scene-number", gesture: "シーンの番号にフォーカスを置いて押す" },
  song: { selector: "main.song", gesture: "曲の画面にフォーカスを置いて押す" },
  roll: { selector: ".roll-grid .note", gesture: "ノートにフォーカスを置いて押す" },
  velocity: { selector: ".velocity", gesture: "強さの棒にフォーカスを置いて押す" },
  chain: { selector: ".device.open [role=slider]", gesture: "つまみにフォーカスを置いて押す" },
  clip: { selector: ".clip-sound [role=slider]", gesture: "ハンドルにフォーカスを置いて押す" },
  lane: { selector: ".lane-plot", gesture: "エンベロープの点を選んで押す" },
  line: { selector: ".song-line .lane-plot", gesture: "曲の線の点を選んで押す" },
  warp: { selector: ".marker-strip", gesture: "ワープのマーカーの帯で押す" },
  slice: { selector: ".marker-strip", gesture: "切れ目の帯で押す" },
  table: { selector: ".cut-wave [role=slider]", gesture: "切る範囲の端にフォーカスを置いて押す" },
  lfo: { selector: ".lfo-target [role=slider]", gesture: "LFO の量か始まりのつまみにフォーカスを置いて押す" },
  browser: { selector: ".sound-list", gesture: "見つけた音の一覧で押す" },
  pads: { selector: ".pad-grid", gesture: "パッドのマス目で押す" },
  dialog: { selector: "[role=alertdialog]", gesture: "ダイアログの中で押す" },
};

/** ラックの境を越えるキー。ラックのある台本で調べる (visual/mapRacks.ts): 押し方と、押す前にフォーカスを置くデバイス。 */
export const CROSS: ReadonlyMap<string, { press: string; from: string; gesture: string }> = new Map([
  ["⇧⌘↑", { press: "Shift+Meta+ArrowUp", from: "8 Gain", gesture: "ラックの隣のデバイスにフォーカスを置いて押す" }],
  [
    "⇧⌘↓",
    { press: "Shift+Meta+ArrowDown", from: "6 Crush", gesture: "次のチェーンのあるデバイスにフォーカスを置いて押す" },
  ],
]);

/** 欄を開いて、別に調べる場所。 */
const OWN = ["chain", "lane", "clip", "warp", "slice", "table", "lfo", "browser", "pads", "song", "track"] as const;
type Own = (typeof OWN)[number];

/**
 * キーの操作。キーの登録簿 (src/logic/keymap.ts) から作る: ここに、キーを 1 つも書かない。
 * デバイスチェーンの欄の中だけのキー (`chain`) と、エンベロープの欄の中だけのキー (`lane`) は、欄を開いて調べる
 * (visual/mapChain.ts、visual/mapLane.ts)。クリップの波形のキー (`clip`) と、ワープのマーカーの帯のキー (`warp`) は visual/mapWarp.ts、切れ目の帯のキー (`slice`) は visual/mapSlice.ts、音から切る範囲の端のキー (`table`) は visual/mapCut.ts、
 * LFO のつまみのキー (`lfo`) は visual/mapLfo.ts、見つけた音の一覧のキー (`browser`) は visual/mapSounds.ts、
 * 曲の画面のキー (`song`) は visual/mapSong.ts、トラックの見出しのキー (`track`) は visual/mapTracks.ts。
 * ダイアログの中だけのキーと、窓を閉じるキー (終える依頼が通ると、画面はそこで終わる) は、visual/mapOverlays.ts が見る。
 */
export function keyRows(where: Own | "elsewhere"): (Control & Gesture)[] {
  return OPERATIONS.filter((operation) => operation.chords.length > 0 && operation.id !== "close").flatMap(
    (operation) => {
      const area = operation.areas.find((candidate) => candidate !== "dialog");
      if (area === undefined || (OWN.find((own) => own === area) ?? "elsewhere") !== where) return [];
      const { selector, gesture } = FOCUS[area];
      const first = firstOf(operation.id);
      return [
        {
          component: WINDOW,
          role: KEY,
          name: operation.chords.map((chord) => formatChord(chord)).join(" / "),
          gesture: first?.gesture ?? gesture,
          act: async (page: Page) => {
            for (const [index, chord] of operation.chords.entries()) {
              await page.locator(selector).first().focus();
              for (const key of first?.keys ?? []) await page.keyboard.press(key);
              // 準備で送ったものは、このキーの送ったものではない。
              if (index === 0) await takeReceived(page);
              await page.keyboard.press(pressOf(chord));
              for (const key of first?.reply ?? []) await page.keyboard.press(key);
            }
          },
        },
      ];
    },
  );
}
