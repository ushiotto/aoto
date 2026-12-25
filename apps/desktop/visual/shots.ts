// スクリーンショットに撮る画面の状態の一覧。足すときはここに 1 つ足す。
// 台本 (script) は crates/aoto-harness/tests/gui_scripts.rs にあり、clicks の 1 つ 1 つが台本の 1 手を送る。
import { AUDIO_SCRIPTS } from "./scripts/audio";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import { SCRIPTS } from "./scripts/index";
import type { AudioStep, Script } from "./stage";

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
  /**
   * そのあと、順に押すキー (Playwright の書き方: `Meta+w`)。キーは、依頼を送らないもの (欄・ダイアログを開く) だけ。
   * `dialog` は、キーを押したあとに出ているはずのダイアログの名前。
   */
  keys?: { press: string[]; dialog: string };
  /** 最後に「Save As」を押し、いまのファイルに保存する (下の帯に、ファイルの場所が入った CLI の行が出る)。 */
  saveAs?: true;
  /** 撮る前に、セッションの領域を右下の端までスクロールする。 */
  scrolled?: true;
  /**
   * 文書の台本 (visual/scripts/dialogs.ts) から始め、順にボタンを押す。`script` は使わない。`shows` は、押したあとに
   * 出ているはずのダイアログの名前 (出ていないはずなら null)。
   */
  dialogs?: { script: keyof typeof DIALOG_SCRIPTS; presses: string[]; shows: string | null };
  /**
   * 音声の設定の欄を開き、順に操作する。`audio` は音声の台本の名前 (visual/scripts/audio.ts) で、
   * `acts` の 1 つ 1 つが、その台本の 1 手を送る。
   */
  preferences?: { audio: keyof typeof AUDIO_SCRIPTS; acts: PreferenceAct[] };
}

/** その状態の台本。 */
export const scriptOf = (shot: Shot): Script => SCRIPTS[shot.script];

/** その状態の、音声の台本の手。 */
export const audioStepsOf = (shot: Shot): AudioStep[] => AUDIO_SCRIPTS[shot.preferences?.audio ?? "running"].steps;

/** 音声の設定の欄での操作: 項目を選ぶか、ボタンを押す (どちらも、アクセシブルな名前で指す)。 */
export type PreferenceAct = { select: string; option: string } | { click: string };

const SONG = "/Users/demo/Music/night drive.aoto";
/** 下の帯に 1 行では収まらない長さ (最小の窓で 3 行ぶん)。 */
const LONG_PATH =
  "/Users/demo/Music/projects/2026/drafts and sketches/collaborations with a very long folder name/another deeply nested folder for the bounced stems and resampled takes/a very long project file name that does not fit in the bar (final, really final, v12, mastered at 174 bpm, do not delete).aoto";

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
    name: "conflict",
    shows: "保存しようとしたら、ファイルがほかで書き換えられていた。見つかった版と、選べること",
    script: "demo",
    dialogs: { script: "conflict", presses: ["Save"], shows: "ファイルが、ほかで書き換えられています" },
  },
  {
    name: "conflict-again",
    shows: "見た版を置き換えようとしたら、ファイルがまた変わっていた。新しい版を見せて、尋ね直す",
    script: "demo",
    dialogs: {
      script: "conflict",
      presses: ["Save", "この版を置き換える"],
      shows: "確かめているあいだに、ファイルがまた変わりました",
    },
  },
  {
    name: "conflict-replace",
    shows: "また変わった版を置き換える前に、その版を見せて、別に確かめる",
    script: "demo",
    dialogs: {
      script: "conflict",
      presses: ["Save", "この版を置き換える", "この版を置き換える…"],
      shows: "新しい版を置き換えますか?",
    },
  },
  {
    name: "conflict-reopen",
    shows: "ディスクの版を開き直すと、保存していない編集が失われる。確かめる",
    script: "demo",
    dialogs: {
      script: "conflict",
      presses: ["Save", "ディスクの版を開き直す"],
      shows: "保存していない編集を捨てて、開き直しますか?",
    },
  },
  {
    name: "recovery",
    shows: "起動したとき、前の起動の作業が 3 つ残っていた (1 つは、まだ保存していなかったもの。1 つは、読めない)",
    script: "demo",
    dialogs: { script: "recovery", presses: [], shows: "前の起動の、保存していない作業があります" },
  },
  {
    name: "recovery-mismatch",
    shows: "取り戻そうとしたら、ファイルの中身が作業を始めたときと違った。何が違うかを言って、確かめる",
    script: "demo",
    dialogs: {
      script: "recovery",
      presses: ["night drive.aoto の作業を取り戻す"],
      shows: "ファイルの中身が、作業を始めたときと違います",
    },
  },
  {
    name: "recovery-discard",
    shows: "作業を捨てる前に確かめる",
    script: "demo",
    dialogs: { script: "recovery", presses: ["night drive.aoto の作業を捨てる"], shows: "この作業を捨てますか?" },
  },
  {
    name: "recovery-done",
    shows: "取り戻した。まだ保存していない",
    script: "demo",
    dialogs: {
      script: "recovery",
      presses: ["night drive.aoto の作業を取り戻す", "それでも取り戻す"],
      shows: "作業を取り戻しました",
    },
  },
  {
    name: "recovery-later",
    shows: "「あとで」を選んだ。下の帯に、残っている作業のしるしだけが出る",
    script: "demo",
    dialogs: { script: "recovery", presses: ["あとで"], shows: null },
  },
  {
    name: "protection-degraded",
    shows: "保存していない編集を記録できていない。下の帯に、理由と、残っている作業のしるしが出る",
    script: "demo",
    dialogs: { script: "degraded", presses: ["あとで"], shows: null },
  },
];
