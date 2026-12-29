// 名前と場所が長くて、入りきらない状態。一覧 (visual/panelShots.ts) に並ぶ。
import type { Shot } from "./shots";

// 下の帯に 1 行では収まらない長さ (最小の窓で 3 行ぶん)。
const LONG_PATH =
  "/Users/demo/Music/projects/2026/drafts and sketches/collaborations with a very long folder name/another deeply nested folder for the bounced stems and resampled takes/a very long project file name that does not fit in the bar (final, really final, v12, mastered at 174 bpm, do not delete).aoto";

export const LONG_SHOTS: Shot[] = [
  {
    name: "long-names",
    shows: "長い名前 (トラック・シーン・クリップ・ファイル)",
    script: "long_names",
    clicks: ["Sub Bass With A Very Long Descriptive Name シーン1 Reese Fold Variation 12 (resampled, bounced)"],
    path: LONG_PATH,
  },
  {
    name: "long-status",
    shows: "下の帯の CLI の行が長い (長い場所へ保存した)",
    script: "long_names",
    path: LONG_PATH,
    saveAs: true,
  },
  {
    name: "long-status-lost",
    shows: "下の帯に、消えたトラックの MIDI の割り当てのことわりと、長い CLI の行 (長い場所へ保存した)",
    script: "mappings_lost",
    path: LONG_PATH,
    saveAs: true,
  },
];
