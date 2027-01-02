import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { asRefusal, type SentOutcome } from "./logic/refusal";
import type { ClipRequest, LineRequest, ReadRequest } from "./logic/request";
import { createTurns } from "./logic/silencing";
import type {
  AudioStatus,
  ExternalChange,
  JobChange,
  JobEnd,
  Meters,
  MidiStatus,
  MovingChange,
  OverdubChange,
  PerformanceChange,
  PlayheadChange,
  ProtectionChange,
  SamplesChange,
  ReadAnswer,
  RecordingChange,
  Request,
  SentView,
  SoundsSeen,
} from "./types";

/**
 * CLI など、画面の外から来た変更を受け取る。購読が成り立ってから、購読解除の関数を返す:
 * 成り立つ前に起きた変更は届かないので、いまの状態を読むのは、これを待ってから (src/hooks/useViewSync.ts)。
 */
export const onExternalChange = (handler: (change: ExternalChange) => void): Promise<() => void> =>
  listen<ExternalChange>("external_change", (e) => {
    handler(e.payload);
  });

/**
 * 再生位置の訂正: 位置に関わる変更が音声スレッドに当たったあとと、音声の流れが止まった・開き直したあとに、1 度ずつ届く
 * (フレームごと・拍ごとには届かない)。購読が成り立ってから、購読解除の関数を返す。
 */
export const onPlayheadMoved = (handler: (change: PlayheadChange) => void): Promise<() => void> =>
  listen<PlayheadChange>("playhead_moved", (e) => {
    handler(e.payload);
  });

/**
 * 依頼なしで、保存していない編集の守りの状態が変わった (2 秒おきの書き出しだけが失敗した、など)。変わったときに 1 度だけ届く。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onProtectionChanged = (handler: (change: ProtectionChange) => void): Promise<() => void> =>
  listen<ProtectionChange>("protection_changed", (e) => {
    handler(e.payload);
  });

/**
 * 音声の状態が変わった (設定を変えた、デバイスがいなくなった、立て直した)。画面の外からでも、ひとりでにでも届く。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onAudioChanged = (handler: (status: AudioStatus) => void): Promise<() => void> =>
  listen<AudioStatus>("audio_changed", (e) => {
    handler(e.payload);
  });

/**
 * MIDI の入力の状態が変わった (つないだ、抜いた、選んだ、何か届いた)。変わったときだけ、1 秒に 10 回まで届く。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onMidiChanged = (handler: (status: MidiStatus) => void): Promise<() => void> =>
  listen<MidiStatus>("midi_changed", (e) => {
    handler(e.payload);
  });

/**
 * 進んでいる仕事 (音声ファイルの取り込みなど) が始まった・進んだ・無くなった。誰が始めたものでも届く。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onJobChanged = (handler: (change: JobChange) => void): Promise<() => void> =>
  listen<JobChange>("job_changed", (e) => {
    handler(e.payload);
  });

/**
 * 録音が進んだ・終わった。誰が始めたものでも届く。購読が成り立ってから、購読解除の関数を返す。
 */
export const onRecordingChanged = (handler: (change: RecordingChange) => void): Promise<() => void> =>
  listen<RecordingChange>("recording_changed", (e) => {
    handler(e.payload);
  });

/**
 * 録っている演奏の、曲に並ぶことになるものが替わった。鳴り続けているだけなら、届かない。番号が飛んでいたら、{@link wantPerformance}。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onPerformanceChanged = (handler: (change: PerformanceChange) => void): Promise<() => void> =>
  listen<PerformanceChange>("performance_changed", (e) => {
    handler(e.payload);
  });

/**
 * 重ねて録っているクリップに、弾き終えたノートが増えた。番号が飛んでいたら、{@link wantPerformance}。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onOverdubChanged = (handler: (change: OverdubChange) => void): Promise<() => void> =>
  listen<OverdubChange>("overdub_changed", (e) => {
    handler(e.payload);
  });

/** 録っている演奏と、重ねて録っているノートの全体を頼む。答えは、次の {@link onPerformanceChanged} と {@link onOverdubChanged} (録っていなければ、来ない)。 */
export const wantPerformance = (): Promise<void> => emit("performance_wanted");

/**
 * 画面が始めた仕事が終わった (結果つき)。CLI が始めたものは、{@link onExternalChange} で届く。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onJobEnded = (handler: (end: JobEnd) => void): Promise<() => void> =>
  listen<JobEnd>("job_ended", (e) => {
    handler(e.payload);
  });

/**
 * 「まだ見ている途中」と答えた音声ファイルの状態が見えた (src/logic/onDisk.ts)。購読が成り立ってから、購読解除の関数を返す。
 */
export const onSoundsSeen = (handler: (change: SoundsSeen) => void): Promise<() => void> =>
  listen<SoundsSeen>("sounds_seen", (e) => {
    handler(e.payload);
  });

/**
 * サンプラーの音を読み込めた (読めなかった)。プロジェクトは変わらないので、音の状態だけが届く (src/logic/samplesChange.ts)。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onSamplesChanged = (handler: (change: SamplesChange) => void): Promise<() => void> =>
  listen<SamplesChange>("samples_changed", (e) => {
    handler(e.payload);
  });

/**
 * いま出ている音の大きさ。窓が見えているあいだ、変わったときだけ、1 秒に 20 回まで届く (値は `aoto --live meters` と同じ)。
 * 購読が成り立ってから、購読解除の関数を返す。
 */
export const onMeters = (handler: (meters: Meters) => void): Promise<() => void> =>
  listen<Meters>("meters", (e) => {
    handler(e.payload);
  });

/**
 * 線が動かしている値。窓が見えているあいだ、変わったときだけ、1 秒に 20 回まで届く (値は、CLI の `driven` の `heard` と同じ)。
 * 先の並びは、替わったときと、{@link wantMoving} のあとにだけ載る。購読が成り立ってから、購読解除の関数を返す。
 */
export const onMoving = (handler: (change: MovingChange) => void): Promise<() => void> =>
  listen<MovingChange>("moving", (e) => {
    handler(e.payload);
  });

/** 線が動かしている先の並びを頼む。答えは、次の {@link onMoving}。 */
export const wantMoving = (): Promise<void> => emit("moving_wanted");

/** Finder から窓へ運ばれてきたファイル。`at` は、画面の点 (`clientX` / `clientY` と同じ)。 */
export type FileDrag =
  | { type: "enter"; paths: string[]; at: { x: number; y: number } }
  | { type: "over"; at: { x: number; y: number } }
  | { type: "drop"; at: { x: number; y: number } }
  | { type: "leave" };

/**
 * ファイルが、窓の上に来た・動いた・落ちた・出ていった。購読が成り立ってから、購読解除の関数を返す。
 *
 * 位置は、型の名前 (`PhysicalPosition`) と違い、macOS では、もう画面の点で届く (wry の `wkwebview/drag_drop.rs`)。画面の倍率で割らない。
 */
export const onFileDrag = (handler: (drag: FileDrag) => void): Promise<() => void> =>
  getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (payload.type === "leave") {
      handler({ type: "leave" });
      return;
    }
    const at = { x: payload.position.x, y: payload.position.y };
    if (payload.type === "enter") handler({ type: "enter", paths: payload.paths, at });
    else handler({ type: payload.type, at });
  });

/**
 * 窓を閉じようとした (赤いボタン、メニューの Close Window・Quit)。アプリは、自分では閉じずに、これを知らせる。
 * 閉じるかどうかは、画面が決めて、終える依頼 (`quit`) を送る (src/logic/close.ts)。
 * 購読が成り立ってから、購読解除の関数を返す。
 *
 * 受け取ったことは、すぐにアプリへ答える。答えが無ければ、アプリは、画面が固まっているとみなして、ネイティブの
 * ダイアログで尋ねる (src-tauri/src/closing.rs)。
 */
export const onCloseRequested = (handler: () => void): Promise<() => void> =>
  listen("close_requested", () => {
    // 届かなければ、アプリがネイティブのダイアログで尋ねる。ここですることは無い。
    emit("close_acknowledged").catch(() => {});
    handler();
  });

/** 送る順の番号。どちらの入口も、同じ数え方で。 */
const turn = createTurns(crypto.randomUUID());

/**
 * アプリに依頼する唯一の入口。CLI (`aoto --live ...`) が送るものと同じ形で、アプリの中の同じ実行口に届く。
 * 依頼の組み立て (前提の文書と revision を添える) は src/logic/request.ts。
 *
 * 断られても reject しない: 結果は、通ったあとの表示か、種類つきの断り ({@link SentOutcome}) のどちらか。
 * 呼ぶ側は、断りの種類で反応を選ぶ (src/logic/refusal.ts)。
 */
export const execute = (request: Request): Promise<SentOutcome> =>
  invoke<SentView>("execute", { request, turn: turn(request) }).then(
    (view): SentOutcome => ({ ok: true, view }),
    (error: unknown): SentOutcome => ({ ok: false, refusal: asRefusal(error) }),
  );

/** クリップを読む依頼を、{@link execute} と同じ入口に送る。呼ぶのは、開いているクリップの持ち主 (src/logic/openClip.ts) だけ。 */
export const readClip = (request: ClipRequest): Promise<SentOutcome> => execute(request);

/** 曲の時間の線を読む依頼を、{@link execute} と同じ入口に送る。呼ぶのは、開いている線の持ち主 (src/logic/openLine.ts) だけ。 */
export const readLine = (request: LineRequest): Promise<SentOutcome> => execute(request);

/** 波形の絵を読む依頼を、{@link execute} と同じ入口に送る。答えに、表示の全体は付かない。断られたら null。 */
export const read = (request: ReadRequest): Promise<ReadAnswer | null> =>
  invoke<ReadAnswer>("execute", { request, turn: turn(request) }).catch(() => null);

const FILTERS = [{ name: "aoto プロジェクト", extensions: ["aoto"] }];

/** 開くファイルを選んでもらう。やめたら null。 */
export const pickFileToOpen = () => open({ multiple: false, directory: false, filters: FILTERS });

/** 保存先を選んでもらう。やめたら null。 */
export const pickFileToSave = (current: string | null) =>
  save({ defaultPath: current ?? "untitled.aoto", filters: FILTERS });

/** 音を書き出す先を選んでもらう (あるファイルなら、置き換えてよいかも、ここで尋ねる)。やめたら null。 */
export const pickFileToExport = (suggested: string) =>
  save({ defaultPath: suggested, filters: [{ name: "WAV", extensions: ["wav"] }] });

/** ステムを入れる、新しいフォルダの名前と場所を決めてもらう。もう何かあれば、アプリが断る。やめたら null。 */
export const pickNewFolder = (suggested: string) =>
  save({ defaultPath: suggested, title: "ステムを入れる新しいフォルダ" });

/** 音声ファイルを選んでもらう (読めるのは WAV だけ)。やめたら null。 */
export const pickAudioFile = () =>
  open({ multiple: false, directory: false, filters: [{ name: "WAV", extensions: ["wav"] }] });

/** 読む MIDI ファイルを選んでもらう。やめたら null。 */
export const pickMidiFile = () =>
  open({ multiple: false, directory: false, filters: [{ name: "MIDI", extensions: ["mid", "midi"] }] });

/** MIDI ファイルの保存先を選んでもらう。やめたら null。 */
export const pickMidiFileToSave = (suggested: string) =>
  save({ defaultPath: suggested, filters: [{ name: "MIDI", extensions: ["mid"] }] });

/** フォルダ (ライブラリの置き場所、音を探すところ) を選んでもらう。やめたら null。 */
export const pickFolder = () => open({ multiple: false, directory: true });

/** 保存していない変更を捨ててよいか確かめる。`problem` は、先に言っておくこと (演奏を曲に並べられなかった、など)。 */
export const confirmDiscard = (problem: string | null) =>
  ask(`${problem === null ? "" : `${problem}\n\n`}保存していない変更があります。捨てて続けますか?`, {
    title: "aoto",
    kind: "warning",
  });
