// 機能地図 (docs/feature-map.md) の、音を書き出すダイアログと、トラックをバウンスするダイアログと、その結果の帯の行。部品 1 つごとに、開き直して調べる。
import type { Page } from "@playwright/test";
import { open, pressAll } from "./app";
import { controlSurvey } from "./mapChain";
import type { Survey } from "./mapParts";
import type { Press, Script } from "./stage";

const FIELD = ["button", "select", "input"].map((field) => `[role=alertdialog] ${field}`).join();
const SONG: Press[] = [
  { list: "書き出すもの", option: "曲" },
  { list: "余韻", option: "鳴り終わるまで" },
  "ループの範囲",
];
const DEEP: Press = { list: "形式", option: "24 bit" };

/** 台本にある、バウンスの注文。 */
const REPLACED: Press[] = ["最後の 1 周だけ", "もとのトラックを消す", "バウンス"];

export function exportSurveys(state: Script): Survey[] {
  const opened =
    (dialogs: "exports" | "exports_blocked", ...presses: Press[]) =>
    async (page: Page) => {
      await open(page, state, { lenient: true, dialogs });
      await pressAll(page, ["音を書き出す", ...presses]);
    };
  const bouncing =
    (...presses: Press[]) =>
    async (page: Page) => {
      await open(page, state, { lenient: true, dialogs: "bounces" });
      await pressAll(page, ["Bass のデバイスチェーン", "行き先の面", "Bass をバウンスする", ...presses]);
    };
  return [
    controlSurvey("bounce", bouncing(), FIELD, 1),
    controlSurvey("bounce-done", bouncing(...REPLACED), ".export-news button", 1),
    controlSurvey("export", opened("exports"), FIELD, 1),
    controlSurvey(
      "export-level",
      opened("exports", DEEP, "ピーク", "True Peak", "LUFS"),
      "[data-operation=export_dither], .export-row:nth-child(4) input",
      1,
    ),
    controlSurvey("export-song", opened("exports", ...SONG), ".export-row input, .export-row:nth-child(2) button", 1),
    controlSurvey(
      "export-seconds",
      opened("exports", { list: "余韻", option: "秒数を決める" }),
      ".export-row:nth-child(2) input",
      1,
    ),
    controlSurvey(
      "export-refused",
      opened("exports_blocked", DEEP, "書き出す…"),
      "[data-operation=export_place], [data-operation=export_start]",
      1,
    ),
    controlSurvey("export-done", opened("exports", DEEP, "書き出す…"), ".export-news button", 1),
  ];
}
