// 機能地図 (docs/feature-map.md) の、録音と、音の書き出し (visual/mapExports.ts) の行: 空のスロットの録音のボタン、録音の帯、演奏を曲に録るボタンと結果の帯、モニターの欄と帯、MIDI の割り当てを待つ帯。テイクの一覧は、ほかのダイアログと同じ (visual/mapOverlays.ts)。
import type { Page } from "@playwright/test";
import { open } from "./app";
import { controlSurvey, openClip } from "./mapChain";
import { exportSurveys } from "./mapExports";
import { midiSurveys } from "./mapMidi";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

const BAR = ".recording-bar button";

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
  ...exportSurveys(state),
  ...midiSurveys(state),
];
