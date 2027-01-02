// 画面全体のテストの、アプリ役の状態と、依頼への答え方 (使うのは src/test/appHarness.tsx)。
import type {
  AudioReport,
  PresetReport,
  KeyReport,
  ReadAnswer,
  Refusal,
  Request,
  SentView,
  TakeList,
  View,
} from "../types";
import type { Outcome, SentOutcome } from "../logic/refusal";
import { audioReport, view } from "./fixtures";
import { midiStatus } from "./midiFixtures";
import type { ClipRequest, LineRequest, ReadRequest } from "../logic/request";
import { createOpenedLines } from "./linesSent";
import { outlineOf, tableBy, tempoOf } from "./samplerFixture";
import { createSentLists } from "./sentLists";
import { clipOf, createOpened } from "./summary";

export { clipOf } from "./summary";

/** 依頼への答え: 変わるところだけを書いた表示か、断り。 */
export type Answer = Partial<View> | Refusal;
export type Answering = (request: Request, current: View) => Answer;

/** 何も入っていないライブラリ。 */
export const NO_PRESETS: PresetReport = { folder: "/Users/me/Music/aoto", presets: [] };

/** アプリ役の状態。 */
export const app: {
  /** 画面に渡した中身の覚え (アプリ本体の `AppState` と同じ)。 */
  opened: ReturnType<typeof createOpened>;
  lines: ReturnType<typeof createOpenedLines>;
  songs: ReturnType<typeof createSentLists>;
  current: View;
  audio: AudioReport;
  answering: Answering;
  unlisted: Refusal | null;
  takes: TakeList | Refusal;
  /** ライブラリの一覧の答え。 */
  library: PresetReport | Refusal;
  /** 人が選んだキー。null なら、答えに付けない。 */
  keys: KeyReport | null;
} = {
  opened: createOpened(),
  lines: createOpenedLines(),
  songs: createSentLists(),
  current: view(),
  audio: audioReport(),
  answering: () => ({}),
  unlisted: null,
  takes: { takes: [], unreadable: [], bytes: 0 },
  library: NO_PRESETS,
  keys: null,
};

/** 画面に何を渡したかを、忘れる。 */
export function forget() {
  app.opened = createOpened();
  app.lines = createOpenedLines();
  app.songs = createSentLists();
}

/** 読むだけの依頼 (何も変えない)。 */
export const isRead = (request: Request) =>
  request.op === "show" ||
  request.op === "midi_status" ||
  request.op === "audio_status" ||
  request.op === "audio_devices" ||
  request.op === "take_list" ||
  request.op === "preset_list" ||
  request.op === "keys" ||
  request.op === "sound_search" ||
  request.op === "sound_outline" ||
  request.op === "sound_tempo";

export const isRefusal = (answer: Answer): answer is Refusal => "kind" in answer;

/** 通し番号を 1 進めて、いまの状態を置き換える (何かを変えうる依頼が通った)。 */
export function advance({ started, imported, ...change }: Partial<View>): View {
  app.current = { ...app.current, ...change, sequence: String(BigInt(app.current.sequence) + 1n) };
  // 始めた仕事の名前と、取り込んだものは、その依頼への答えにだけ付く。
  return { ...app.current, ...(started !== undefined && { started }), ...(imported && { imported }) };
}

/** 画面に渡す表示: 中身は、開いているクリップが変わったときに、それだけ。 */
export const forWindow = (whole: View, all = false): SentView =>
  app.songs.send(app.lines.show(app.opened.show(whole)), all);

/** 波形の絵を読む依頼への答え。 */
export function readBy(request: ReadRequest): ReadAnswer | null {
  if (request.op === "clip_tempo") return tempoOf(app.current, request);
  return request.op === "table_outline" ? tableBy(app.current, request) : outlineOf(app.current, request);
}

/** クリップを読む依頼への答え。 */
export function clipBy(request: ClipRequest): SentOutcome {
  const read = app.opened.read(app.current, clipOf(request));
  return app.songs.answer(read.ok ? { ok: true, view: app.lines.numbered(read.view) } : read);
}
/** 曲の時間の線を読む依頼への答え。 */
export const lineBy = (request: LineRequest): SentOutcome =>
  app.songs.answer(app.lines.read(app.opened.show(app.current), request));

/** 依頼 1 つへの答え。読むだけの依頼にはいまの状態を返し、ほかは `app.answering` が決めたとおりに答える。 */
export function answerTo(request: Request): Outcome {
  if (request.op === "show") return { ok: true, view: app.current };
  // 音声の状態と一覧は、いまの表示に添えて返す (通し番号は進まない)。本物と同じく、一覧は `audio_devices` にだけ付く。
  if (request.op === "audio_status") return { ok: true, view: { ...app.current, audio: { status: app.audio.status } } };
  if (request.op === "midi_status") {
    const { status } = app.audio;
    return { ok: true, view: { ...app.current, audio: { status, midi: midiStatus() } } };
  }
  if (request.op === "audio_devices") {
    return app.unlisted === null
      ? { ok: true, view: { ...app.current, audio: app.audio } }
      : { ok: false, refusal: app.unlisted };
  }
  if (request.op === "take_list")
    return "kind" in app.takes
      ? { ok: false, refusal: app.takes }
      : { ok: true, view: { ...app.current, takes: app.takes } };
  if (request.op === "preset_list")
    return "kind" in app.library
      ? { ok: false, refusal: app.library }
      : { ok: true, view: { ...app.current, presets: app.library } };
  if (request.op === "keys") return { ok: true, view: { ...app.current, ...(app.keys && { keys: app.keys }) } };
  const answer = app.answering(request, app.current);
  if (isRefusal(answer)) return { ok: false, refusal: answer };
  // 調べるだけの依頼は、通し番号を進めない。
  if (request.op === "asset_verify" || request.op === "sound_search")
    return { ok: true, view: { ...app.current, ...answer } };
  return { ok: true, view: advance(answer) };
}

/** クリップを読む依頼が、断られた。 */
export const REFUSED: Extract<Outcome, { ok: false }> = {
  ok: false,
  refusal: { kind: "rejected", message: "the clip cannot be read" },
};
