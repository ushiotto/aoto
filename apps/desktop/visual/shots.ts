// スクリーンショットに撮る画面の状態の一覧。足すときはここに 1 つ足す。
// 台本 (script) は crates/aoto-harness/tests/gui_scripts.rs にあり、clicks の 1 つ 1 つが台本の 1 手を送る。
import type { SCRIPTS } from "./scripts/index";

export interface Shot {
  /** 画像の名前 (visual/baseline/<窓の大きさ>/<名前>.png)。 */
  name: string;
  /** 何を見るための状態か。 */
  shows: string;
  /** 台本の名前 (visual/scripts/<名前>.ts)。 */
  script: keyof typeof SCRIPTS;
  /** 開いているファイル。無ければ、まだ保存していないプロジェクト。 */
  path?: string;
  /** 順に押すボタン (アクセシブルな名前)。 */
  clicks?: string[];
}

const SONG = "/Users/demo/Music/night drive.aoto";

export const SHOTS: Shot[] = [
  { name: "demo-idle", shows: "デモプロジェクト。何も再生していない", script: "demo" },
  {
    name: "piano-roll",
    shows: "クリップを選び、ピアノロールにノートが出ている",
    script: "demo_clip_launch",
    clicks: ["Bass シーン2 Reese A"],
  },
  {
    name: "tracks-playing",
    shows: "シーンを再生し、トラックが鳴っている",
    script: "demo_scene_launch",
    clicks: ["Drop 3"],
  },
  { name: "file-saved", shows: "保存済みのファイル (未保存のしるし無し)", script: "demo_tempo_up", path: SONG },
  {
    name: "file-unsaved",
    shows: "保存していない変更がある (● が出る)",
    script: "demo_tempo_up",
    path: SONG,
    clicks: ["テンポを上げる"],
  },
  {
    name: "error",
    shows: "断られた Command のエラーが下の帯に出ている",
    script: "tempo_limit",
    clicks: ["テンポを上げる"],
  },
  { name: "many-tracks", shows: "トラックが多く、横にあふれる", script: "many_tracks" },
  { name: "many-scenes", shows: "シーンが多く、縦にあふれる", script: "many_scenes" },
  {
    name: "long-names",
    shows: "長い名前 (トラック・シーン・クリップ・ファイル)",
    script: "long_names",
    clicks: ["Sub Bass With A Very Long Descriptive Name シーン1 Reese Fold Variation 12 (resampled, bounced)"],
    path: "/Users/demo/Music/a very long project file name that does not fit in the bar.aoto",
  },
  { name: "empty", shows: "空のプロジェクト", script: "empty" },
];
