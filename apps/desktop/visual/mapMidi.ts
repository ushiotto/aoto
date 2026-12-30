// 機能地図 (docs/feature-map.md) の、MIDI ファイルを空のスロットに置く・書き出す部品の行。
import type { Page } from "@playwright/test";
import { open, pressAll } from "./app";
import { controlSurvey } from "./mapChain";
import type { Survey } from "./mapParts";
import type { Press, Script } from "./stage";

export function midiSurveys(state: Script): Survey[] {
  /** Lead の空のスロットを、矢印で選ぶ。`ready` が出るまで待つ (ファイルを読んだ答えは、あとから届く)。 */
  const chosen =
    (ready: string, ...presses: Press[]) =>
    async (page: Page) => {
      await open(page, state, { lenient: true, dialogs: "midi_placed" });
      await page.locator("main.session").focus();
      await page.keyboard.press("ArrowRight");
      await page.keyboard.press("ArrowRight");
      await page.keyboard.press("ArrowRight");
      await pressAll(page, presses);
      await page.locator(ready).first().waitFor();
    };
  /** Bass のクリップを開いて、音を書き出すダイアログを出す。 */
  const writing = async (page: Page) => {
    await open(page, state, { lenient: true, dialogs: "midi_written" });
    await page.locator("main.session").focus();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowDown");
    await pressAll(page, ["音を書き出す"]);
  };
  const FILE = "MIDI ファイル…";
  const CHOOSE = "[data-operation=midi_file_open]";
  const DONE = ".export-news button";
  return [
    controlSurvey("midi-slot", chosen(CHOOSE), CHOOSE, 1),
    controlSurvey(
      "midi-tracks",
      chosen("[role=alertdialog] select", FILE),
      "[role=alertdialog] button, [role=alertdialog] select",
      1,
    ),
    controlSurvey("midi-placed", chosen(DONE, FILE, "置く"), DONE, 1),
    controlSurvey("midi-written", writing, "[data-operation=midi_export_clip]", 1),
  ];
}
