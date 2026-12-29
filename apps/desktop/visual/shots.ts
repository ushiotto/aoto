// スクリーンショットに撮る画面の状態の一覧。足すときはここに 1 つ足す。
// 台本 (script) は crates/aoto-harness/tests/gui_scripts.rs にあり、clicks の 1 つ 1 つが台本の 1 手を送る。
import { CARRY_SHOTS } from "./carryShots";
import { DIALOG_SHOTS } from "./dialogShots";
import { PANEL_SHOTS } from "./panelShots";
import { RECORDING_SHOTS } from "./recordingShots";
import { CLIP_SHOTS } from "./clipShots";
import { SAMPLER_SHOTS } from "./samplerShots";
import { AUDIO_SCRIPTS } from "./scripts/audio";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import { SCRIPTS } from "./scripts/index";
import type { Arranged, AudioStep, NoteAct, Press, Script, SongAct } from "./stage";

export interface Shot {
  /** 画像の名前 (visual/baseline/<窓の大きさ>/<名前>.png)。 */
  name: string;
  /** 何を見るための状態か。 */
  shows: string;
  /** 台本の名前 (visual/scripts/<名前>.ts)。 */
  script: keyof typeof SCRIPTS;
  /** 開いているファイル。無ければ、まだ保存していないプロジェクト。 */
  path?: string;
  /** 先に押す、画面だけの欄を開くボタン (アクセシブルな名前)。何も送らない。 */
  opens?: string;
  /** 順に押すボタン (アクセシブルな名前)。 */
  clicks?: string[];
  /** `clicks` のあとに押す、画面だけの欄を開くボタン。何も送らない。 */
  last?: string;
  /** そのあと、このトラックのデバイスチェーンの欄を開き、このデバイス (`<番号> <種類>`) のつまみを出し、{@link Arranged} のとおりに整える。何も送らない。 */
  chain?: { track: string; device: string } & Arranged;
  /** そのあと、欄の中の、画面だけのボタンを押す。何も送らない。 */
  maps?: string;
  /** そのあと、開いているクリップのエンベロープの欄を開く。`target` は先の名前、`point` は選ぶ点 (1 始まり)。何も送らない。 */
  lane?: { target: string; point?: number };
  /** そのあと、開いているクリップの、この番号 (1 始まり) のワープのマーカーを選ぶ。何も送らない。 */
  marker?: number;
  /** そのあと、選んだマーカーを掴み、これだけ (px) 右へ運んだところを撮る (離さない)。何も送らない。 */
  drags?: number;
  /** そのあと、曲の画面で、目盛りの幅の `from` の割合のところを掴んで `to` まで引く (離さない) か、矢印を順に押して配置を選ぶか、配置を掴んで引く (離さない)。何も送らない。 */
  song?: SongAct;
  /** そのあと、開いているクリップのノートを選ぶ。何も送らない。 */
  notes?: NoteAct;
  /** そのあと、このトラックの行き先の欄を開く。何も送らない。 */
  routing?: string;
  /** そのあと、順に押すキー (`Meta+w`)。依頼を送らないものだけ。`dialog` は、そのあとに出ているはずのダイアログの名前。 */
  keys?: { press: string[]; dialog: string };
  /** 音声の台本の名前 (visual/scripts/audio.ts): 欄を開かずに、いまの状態だけを使う。 */
  hears?: keyof typeof AUDIO_SCRIPTS;
  /** 最後に「Save As」を押し、いまのファイルに保存する (下の帯に、ファイルの場所が入った CLI の行が出る)。 */
  saveAs?: true;
  /** 最後に、このスロットのクリップか、一覧の見つけた音を掴み、このスロットの上まで運んだところを撮る (離さない)。何も送らない。 */
  carries?: { from: string | { sound: string }; to: string };
  /** 最小の窓でも、スクロールしないで全体が見えているはずのもの (セレクターと、いくつあるか)。 */
  seen?: Readonly<Record<string, number>>;
  /** 撮る前に、セッションの領域を右下の端までスクロールする。 */
  scrolled?: true;
  /**
   * 文書の台本 (visual/scripts/dialogs.ts) から始め、順にボタンを押す (か、一覧から選ぶ)。`script` は使わない。`shows` は、押したあとに
   * 出ているはずのダイアログの名前 (出ていないはずなら null)。`slot` は、先に、左上から矢印で選ぶスロット (起動しないで開く)。
   * `types` は、押したあとに、フォーカスのある欄へ 1 度に入れる文字。`sound` は、最後に、見つけた音の一覧でその名前の行を選び、
   * その `presses` のボタンを順に押す。
   */
  dialogs?: {
    script: keyof typeof DIALOG_SCRIPTS;
    presses: Press[];
    types?: string;
    sound?: { name: string; presses: string[] };
    slot?: { right: number; down: number };
    shows: string | null;
  };
  /**
   * 音声の設定の欄を開き、順に操作する。`audio` は音声の台本の名前 (visual/scripts/audio.ts) で、
   * `learning` なら、割り当ての面で「割り当てる」を押しておく (何も送らない)。`acts` の 1 つ 1 つが、その台本の 1 手を送る。
   */
  preferences?: {
    audio: keyof typeof AUDIO_SCRIPTS;
    face?: "MIDI" | "Map" | "Input";
    learning?: true;
    acts: PreferenceAct[];
  };
}

/** その状態の台本と、音声の台本の手。 */
export const scriptOf = (shot: Shot): Script => SCRIPTS[shot.script];
export const audioStepsOf = (shot: Shot): AudioStep[] => AUDIO_SCRIPTS[shot.preferences?.audio ?? "running"].steps;

/** 音声の設定の欄での操作: 項目を選ぶか、ボタンを押す (どちらも、アクセシブルな名前で指す)。 */
export type PreferenceAct = { select: string; option: string } | { click: string };

const SONG = "/Users/demo/Music/night drive.aoto";
// 下の帯に 1 行では収まらない長さ (最小の窓で 3 行ぶん)。
const LONG_PATH =
  "/Users/demo/Music/projects/2026/drafts and sketches/collaborations with a very long folder name/another deeply nested folder for the bounced stems and resampled takes/a very long project file name that does not fit in the bar (final, really final, v12, mastered at 174 bpm, do not delete).aoto";

export const SHOTS: Shot[] = [
  { name: "demo-idle", shows: "デモプロジェクト。何も再生していない", script: "demo" },
  {
    name: "tracks-playing",
    shows: "シーンを再生し、トラックが鳴っている",
    script: "demo_scene_launch",
    clicks: ["Drop 3"],
  },
  {
    name: "launching",
    shows:
      "起動の状態: Lead は止まるのを、Bass の 4 つめは始まるのを待ち、Kick は起動し直しを待つ。クリップの再生位置が出ている",
    script: "launching",
    clicks: ["Lead シーン1 空", "Bass シーン4 Sub Only", "Kick シーン3 Kick Dist"],
  },
  ...CLIP_SHOTS,
  ...CARRY_SHOTS,
  {
    name: "mixer",
    shows: "ミキサー: 音量・パン・ミュート・ソロ・アーム・マスターを動かしてあり、0 dB を超えて鳴っている",
    script: "mixer",
    clicks: ["Drop 3", "Lead のソロ"],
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
  {
    name: "transport",
    shows: "トランスポートの帯: 7/8、ループとメトロノームを入れて、2 小節めの途中から再生している",
    script: "transport",
    clicks: ["ループ", "メトロノーム", "再生"],
  },
  {
    name: "click-settings",
    shows: "メトロノームの設定の欄を開き、カウントインを 1 小節に、音量を 1 dB 上げた",
    script: "click_settings",
    opens: "メトロノームの設定",
    clicks: ["カウントインの小節数を上げる", "メトロノームの音量を上げる"],
  },
  {
    name: "transport-error",
    shows: "拍子の上限 (64) を超える操作が断られ、エラーが下の帯に出ている",
    script: "transport_limit",
    clicks: ["拍子の分子を上げる"],
  },
  { name: "many-tracks", shows: "トラックが多く、横にあふれる", script: "many_tracks" },
  { name: "many-scenes", shows: "シーンが多く、縦にあふれる", script: "many_scenes" },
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
  { name: "grid-32x32", shows: "32 トラック × 32 シーン。左上", script: "grid_32x32" },
  {
    name: "grid-32x32-scrolled",
    shows: "32 トラック × 32 シーン。右下までスクロールしても、見出し・音作り・シーンの列が残る",
    script: "grid_32x32",
    scrolled: true,
  },
  { name: "empty", shows: "空のプロジェクト", script: "empty" },
  {
    name: "preferences",
    shows: "音声の設定の欄を開いた。既定の出力で動いている",
    script: "demo",
    preferences: { audio: "running", acts: [] },
  },
  {
    name: "preferences-midi",
    shows: "音声の設定の、MIDI の入力の面: 1 台を使っていて、最後に届いたものが出る。もう 1 台は使わない",
    script: "demo",
    preferences: { audio: "running", face: "MIDI", acts: [] },
  },
  {
    name: "preferences-changed",
    shows: "サンプルレートを選んだ。下の帯に、同じ意味の CLI の行が出る",
    script: "demo",
    preferences: { audio: "running", acts: [{ select: "サンプルレート", option: "96000 Hz" }] },
  },
  {
    name: "close-unsaved",
    shows: "保存していない変更があるまま ⌘W: 保存・保存しない・キャンセルを尋ねる。うしろは操作できない",
    script: "demo_tempo_up",
    path: SONG,
    clicks: ["テンポを上げる"],
    keys: { press: ["Meta+w"], dialog: "保存していない変更があります" },
  },
  {
    name: "close-unsaved-new",
    shows: "まだファイルに保存していないプロジェクトで ⌘Q: 保存は、保存先を選ぶところから",
    script: "demo_tempo_up",
    clicks: ["テンポを上げる"],
    keys: { press: ["Meta+q"], dialog: "保存していない変更があります" },
  },
  {
    name: "shortcuts",
    shows: "⌘/ でショートカットの一覧。キーの登録簿から作った表 (キー、効く場所、同じ操作の CLI)",
    script: "demo",
    keys: { press: ["Meta+/"], dialog: "ショートカット" },
  },
  {
    name: "preferences-lost",
    shows: "固定したデバイスがいなくなって、音が止まっている。開き直しても、まだ見つからない",
    script: "demo",
    preferences: { audio: "lost", acts: [{ click: "Restart" }] },
  },
  {
    name: "preferences-pairs",
    shows: "8 チャンネルのデバイスで、出力チャンネルの組を 3/4 から 5/6 に替えた",
    script: "demo",
    preferences: { audio: "pairs", acts: [{ select: "出力チャンネル", option: "5/6" }] },
  },
  {
    name: "preferences-pair-missing",
    shows: "3/4 を選んであるのに、2 チャンネルのデバイスへ移った: 組は選べず、いまは 1/2 に出ている",
    script: "demo",
    preferences: { audio: "missing", acts: [] },
  },
  ...PANEL_SHOTS,
  ...DIALOG_SHOTS,
  ...SAMPLER_SHOTS,
  ...RECORDING_SHOTS,
];
