// 偽の API (visual/fakeApi.ts) が演じる舞台。Playwright 側が作ってページに渡し、ブラウザの中の偽物が読む。
import type { FileDrag } from "../src/api";
import type { DrawnDisk } from "../src/logic/onDisk";
import type {
  AudioReport,
  Command,
  CommandError,
  Aftermath,
  Meter,
  Meters,
  MovingChange,
  OnDisk,
  PerformanceChange,
  Playhead,
  Refusal,
  RefusedAdd,
  RefusedKeys,
  RefusedRoutes,
  Request,
  Runtime,
  ClipId,
  ClipTempo,
  SampleOutline,
  TableOutline,
  View,
  WholeProject,
} from "../src/types";

/** アプリの答えのもと: 中身の全部を持つ。画面に渡す形にするのは、偽の API ({@link Stage.open} を見る)。 */
export type WholeView = Omit<View, "project" | keyof DrawnDisk> & { project: WholeProject; on_disk?: OnDisk };

/** 線が動かしている先と、その値。音声の流れのあるアプリの台本で、線があるときだけ。 */
export type Moving = Required<Pick<MovingChange, "targets" | "values">>;

/** 台本の 1 手: この Command を送ると、こうなる。crates/aoto-harness/tests/gui_scripts.rs が実際のモデルから作る。 */
export type Step =
  | {
      command: Command;
      project: WholeProject;
      revision: number;
      runtime: Runtime;
      playhead: Playhead;
      refused_routes?: RefusedRoutes[];
      refused_adds?: RefusedAdd[];
      refused_keys?: RefusedKeys[];
      aftermath?: Aftermath;
      moving?: Moving;
    }
  | { command: Command; error: string; why: CommandError };

/** 台本 (visual/scripts/<名前>.ts)。 */
export interface Script {
  project: WholeProject;
  /** `project` の revision (成功した編集の数。再生では増えない)。 */
  revision: number;
  /** 何が鳴っているか。 */
  runtime: Runtime;
  /** つなげない行き先と、アプリが断る理由。なければ、項目ごと無い。 */
  refused_routes?: RefusedRoutes[];
  /** いまは足せない役割と、アプリが断る理由。なければ、項目ごと無い。 */
  refused_adds?: RefusedAdd[];
  refused_keys?: RefusedKeys[];
  /** いちばん新しい編集が、あとに残したこと。なければ、項目ごと無い。 */
  aftermath?: Aftermath;
  /** 再生位置 (音声の流れのないアプリが答えるもの: 命じた位置で、時刻がないので、画面は時間で進めない)。 */
  playhead: Playhead;
  moving?: Moving;
  /** 台本の最後の状態を 0.5 秒鳴らしたときのメーター (エンジンが測ったもの。dB は整数に丸めてある)。 */
  meters: Meters;
  steps: Step[];
}

/**
 * 音声の台本の 1 手: この依頼 (`audio_set` / `audio_restart`) を送ると、こう答える。
 * アプリ本体の `audio_control::Controller` が、テスト用のデバイスの層に対して出したもの (src-tauri/src/audio_tests.rs)。
 */
export type AudioStep = { request: Request; report: AudioReport } | { request: Request; error: string };

/** 音声の台本 (visual/scripts/audio.ts)。 */
export interface AudioScript {
  /** 最初の状態と、デバイスの一覧。 */
  report: AudioReport;
  steps: AudioStep[];
}

/** 文書の台本の 1 手: この依頼を送ると、こう答える。 */
export type DocumentStep = { request: Request; view: WholeView } | { request: Request; refusal: Refusal };

/** クリップ 1 つの、聞こえたテンポ。 */
interface HeardTempo {
  clip: ClipId;
  tempo: ClipTempo;
}

/**
 * 文書の台本 (visual/scripts/dialogs.ts): ファイルを扱うアプリの答えで決まる画面 (保存の競合、前の起動が残した作業)。
 * crates/aoto-harness/tests/gui_dialogs.rs が、本物のアプリの答えから作る。
 */
export interface DocumentScript {
  start: WholeView;
  steps: DocumentStep[];
  /** 読み込んである音の、波形の絵。書かなければ、1 つも無い。 */
  outlines?: SampleOutline[];
  /** 表にした音声ファイルの、並んだ波形の絵。 */
  tables?: TableOutline[];
  /** 音の読めているオーディオクリップの、聞こえたテンポ。 */
  tempos?: HeardTempo[];
  /** 録音の入力に届いている音のメーター。書かなければ、入力は開いていない。 */
  input?: Meter;
  /** 録っている演奏の、曲に並ぶことになるもの。書かなければ、まだ何も鳴っていない。 */
  performed?: PerformanceChange;
  /** 画面の時計が指す時刻 (1970-01-01 UTC からのミリ秒)。答えにある日付からの日数が、いつ撮っても同じになる。書かなければ、本当の時刻。 */
  now?: number;
}

export interface Stage {
  /** いまの状態。 */
  view: WholeView;
  /** 何かが鳴っているあいだの、メーターの読み。 */
  meters: Meters;
  /** 録音の入力のメーター。無ければ、入力は開いていない。 */
  input?: Meter;
  /** 録っている演奏の、曲に並ぶことになるもの。画面が頼んだら、届ける。 */
  performed?: PerformanceChange;
  /** 線が動かしている先と、その値。 */
  moving: Moving | undefined;
  /** 音声の、いまの状態とデバイスの一覧。 */
  audio: AudioReport;
  /** 音声の台本の、まだ起きていない手 (先頭が次)。 */
  audioSteps: AudioStep[];
  /** まだ起きていない手 (先頭が次)。 */
  steps: Step[];
  /** 文書の台本の、まだ起きていない手 (先頭が次)。 */
  documentSteps: DocumentStep[];
  /** 読み込んである音の、波形の絵。 */
  outlines: SampleOutline[];
  tables: TableOutline[];
  tempos: HeardTempo[];
  /** 台本に無い依頼にも、状態を変えずに「成功」と答える (機能地図で、どの操作が何を送るかだけを見るとき)。 */
  lenient: boolean;
  /** 画面から届いた依頼 (古い順)。画面が自分で読む表示と波形の絵は、数えない。 */
  received: Request[];
}

declare global {
  interface Window {
    aotoStage?: Stage;
    /** クリップの中身の答えを、待たせるところ (visual/opening.spec.ts)。無ければ、すぐに答える。 */
    aotoHoldRead?: () => Promise<void>;
    /** Finder からファイルが来たことにするところ。 */
    aotoDragFile?: (drag: FileDrag) => void;
  }
}

/** 掴んで、離さずにおくデバイスと、その上に重ねるチェーンの行。どちらも、トラックの名前を除いた読み上げの名前。 */
export interface HeldDevice {
  device: string;
  over: string;
}

/** チェーンの欄を開いて、撮る前に整えること。 */
export interface Arranged {
  /** ラックは、どれもたたむ。 */
  folded?: true;
  /** そのあと、押すボタン。 */
  press?: string | string[];
  /** そのあと、掴んだままにするデバイス。 */
  holds?: HeldDevice;
}

/** 押すボタンの名前か、一覧から選ぶもの。 */
export type Press = string | { list: string; option: string } | { preset: string };

/** 欄の中の位置 (幅と高さに対する割合)。 */
export type Place = readonly [x: number, y: number];
/** 台本のあとに、開いているピアノロールですること (visual/noteShots.ts)。 */
export interface NoteAct {
  /** はじめに、ノートをすべて選ぶ。 */
  all?: true;
  /** そのあと、`from` から `to` まで囲んだところで止める (離さない)。 */
  frame?: { from: Place; to: Place };
  /** そのあと、1 つめのノートを掴み、これだけ (px) 運んだところで止める (離さない)。 */
  pull?: { x: number; y: number };
  /** `pull` と同じで、Option を押している。 */
  copy?: { x: number; y: number };
  /** そのあと、1 つめのノートの強さの棒を掴み、これだけ (px) 上へ運んだところで止める (離さない)。 */
  louder?: number;
  /** そのあと、表示を 1 オクターブ上げる。 */
  higher?: true;
}

/** 線の欄の絵の `from` を掴み、`by` (幅と高さに対する割合) だけ引いたところで止める (離さない)。 */
export interface LinePull {
  from: Place;
  by: Place;
}

/** 曲の画面ですること: 目盛りを引く (幅の割合。`flag` なら、その名前の拍子の変化を開いてから)、キーを順に押す (そのあとで、線のトラックを `track` に、値を `value` に替え、`panel` ならその欄も開いて、配置か、線の点を引いてもよい)、名前 `move` のはじめの配置を、幅の `by` の割合と `rows` 行だけ引く。 */
export type SongAct =
  | { keys?: readonly string[]; from: number; to: number; flag?: string }
  | { keys: string[]; track?: string; value?: string; panel?: true; line?: LinePull }
  | { move: string; by: number; rows: number };
