// 機能地図 (docs/feature-map.md) の、録音と、音の書き出し (visual/mapExports.ts) の行: 空のスロットの録音のボタン、録音の帯、演奏を曲に録るボタンと結果の帯、モニターの欄と帯、MIDI の割り当てを待つ帯。テイクの一覧は、ほかのダイアログと同じ (visual/mapOverlays.ts)。
import type { Page } from "@playwright/test";
import { open } from "./app";
import { controlSurvey, openClip } from "./mapChain";
import { exportSurveys } from "./mapExports";
import { midiSurveys } from "./mapMidi";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

const BAR = ".recording-bar button";

const NOTES_HERE = ".roll-bar [data-operation=record_start], .roll-bar [data-operation=record_start] + select";

/** 右の端のトラックの、いちばん下のスロットか、いちばん上のスロットを、矢印で選ぶ。 */
const chosen = (state: Script, dialogs: "map_notes_ready", last: boolean) => async (page: Page) => {
  await open(page, state, { lenient: true, dialogs });
  await page.locator("main.session").focus();
  const slots = page.locator(".column:has(.clip)").last().locator(".clip");
  const columns = await page.locator(".column:has(.clip)").count();
  const rows = await slots.count();
  // はじめの 1 度で、左上のスロット。
  const down = last ? rows - 1 : 0;
  for (let step = 0; step < columns + down; step += 1)
    // oxlint-disable-next-line no-await-in-loop -- キーは 1 つずつ順に押す
    await page.keyboard.press(step < columns ? "ArrowRight" : "ArrowDown");
  await page.locator(NOTES_HERE).first().waitFor({ state: "attached" });
};

export const recordingSurveys = (state: Script): Survey[] => [
  controlSurvey("record-ready", openClip(state, "map_record_ready", true), ".roll-bar button", 1),
  controlSurvey(
    "monitor",
    (page: Page) => open(page, state, { lenient: true, dialogs: "map_monitor" }),
    `${BAR}, .strip.audio select`,
    1,
  ),
  controlSurvey(
    "monitor-live",
    (page: Page) => open(page, state, { lenient: true, dialogs: "map_monitor", audio: "monitoring" }),
    BAR,
    1,
  ),
  controlSurvey("learn-bar", (page: Page) => open(page, state, { lenient: true, audio: "learning" }), BAR, 1),
  controlSurvey(
    "record-live",
    (page: Page) => open(page, state, { lenient: true, dialogs: "map_record_live" }),
    `${BAR}, .clip.recording, [data-operation=track_arm][aria-pressed=true]`,
  ),
  controlSurvey("record-result", (page: Page) => open(page, state, { lenient: true, dialogs: "map_takes" }), BAR, 1),
  controlSurvey(
    "perform-live",
    (page: Page) => open(page, state, { lenient: true, dialogs: "perform_live" }),
    "[data-operation^=song_record]",
    1,
  ),
  controlSurvey(
    "perform-result",
    (page: Page) => open(page, state, { lenient: true, dialogs: "perform_laid" }),
    BAR,
    1,
  ),
  // 音源のトラックの、いちばん下の空のスロットと、いちばん上のクリップ。押すと作ってしまうので、矢印で選ぶ。
  controlSurvey("notes-ready", chosen(state, "map_notes_ready", true), NOTES_HERE, 1),
  controlSurvey("notes-over", chosen(state, "map_notes_ready", false), NOTES_HERE, 1),
  controlSurvey(
    "notes-live",
    (page: Page) => open(page, state, { lenient: true, dialogs: "map_notes_live" }),
    `${BAR}, .clip.recording`,
  ),
  controlSurvey(
    "notes-result",
    (page: Page) => open(page, state, { lenient: true, dialogs: "map_notes_laid" }),
    BAR,
    1,
  ),
  ...exportSurveys(state),
  ...midiSurveys(state),
];
