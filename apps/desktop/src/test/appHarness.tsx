// 画面全体のテストの土台。Tauri との境界 (src/api.ts) を、小さなアプリ役に差し替えたうえでアプリを描く。
// 使う側のテストファイルで `vi.mock(import("../api"))` を書くこと (mock はファイルごと)。
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, vi } from "vitest";
import * as api from "../api";
import { App } from "../App";
import type { Outcome } from "../logic/refusal";
import type { AudioReport, AudioStatus, Job, JobEnd, Meters, Protection, Refusal, Request, View } from "../types";
import { audioReport, view } from "./fixtures";

/** テストの文書 (fixtures の `view()` の `document`) と、その次の文書 (新規・開くのあと)。 */
export const DOC = "00000000000000a1.0";
export const NEXT_DOC = "00000000000000a1.1";
/**
 * 下の帯に出る行: サブコマンドと引数 (`command`) が先で、そのあとに、見ていた文書と revision (と、つまみの合言葉) が付く。
 */
export const live = (command: string, revision = 0, gesture?: string, document = DOC) =>
  `$ aoto --live ${command} --expected-document ${document} --expected-revision ${revision}${
    gesture === undefined ? "" : ` --gesture ${gesture}`
  }`;
/** 依頼に付く前提。 */
export const seen = (revision = 0, document = DOC) => ({ expected_document: document, expected_revision: revision });

/** 依頼への答え: 変わるところだけを書いた表示か、断り。 */
type Answer = Partial<View> | Refusal;
type Answering = (request: Request, current: View) => Answer;

/** アプリ役の状態。 */
const app: { current: View; audio: AudioReport; answering: Answering; unlisted: Refusal | null } = {
  current: view(),
  audio: audioReport(),
  answering: () => ({}),
  unlisted: null,
};

/** 読むだけの依頼 (何も変えない)。 */
const isRead = (request: Request) =>
  request.op === "show" ||
  request.op === "audio_status" ||
  request.op === "audio_devices" ||
  request.op === "sample_outline";

const isRefusal = (answer: Answer): answer is Refusal => "kind" in answer;

/** 波形の絵。本物と同じく、読み込んだ音のものだけがあり、いまの中身を名乗る。形は、どの音も同じ。 */
function outlineOf(id: number): Outcome {
  const found = app.current.project.assets?.find((one) => one.id === id);
  const state = app.current.samples?.find((one) => one.asset === id)?.state;
  if (found === undefined || state !== "ready")
    return { ok: false, refusal: { kind: "rejected", message: "not loaded" } };
  const { content } = found.source;
  return { ok: true, view: { ...app.current, sample_outline: { asset: id, content, points: [[-500, 1000]] } } };
}

/** 通し番号を 1 進めて、いまの状態を置き換える (何かを変えうる依頼が通った)。 */
function advance(change: Partial<View>): View {
  app.current = { ...app.current, ...change, sequence: String(BigInt(app.current.sequence) + 1n) };
  return app.current;
}

/**
 * アプリ役を `initial` の状態から始める。読むだけの依頼にはいまの状態を返す。ほかの依頼は、{@link answering} で決めた
 * とおりに答える (決めていなければ、中身を変えずに通す)。通るたびに、本物と同じく通し番号が 1 進む。
 */
export function serve(initial = view(), audio = audioReport()) {
  app.current = initial;
  app.audio = audio;
  app.answering = () => ({});
  app.unlisted = null;
  vi.mocked(api.execute).mockImplementation((request) => {
    if (request.op === "show") return Promise.resolve({ ok: true, view: app.current });
    // 音声の状態と一覧は、いまの表示に添えて返す (通し番号は進まない)。本物と同じく、一覧は `audio_devices` にだけ付く。
    if (request.op === "audio_status")
      return Promise.resolve({ ok: true, view: { ...app.current, audio: { status: app.audio.status } } });
    if (request.op === "audio_devices") {
      return Promise.resolve(
        app.unlisted === null
          ? { ok: true, view: { ...app.current, audio: app.audio } }
          : { ok: false, refusal: app.unlisted },
      );
    }
    if (request.op === "sample_outline")
      return Promise.resolve(outlineOf(typeof request.asset === "number" ? -1 : request.asset.id));
    const answer = app.answering(request, app.current);
    if (isRefusal(answer)) return Promise.resolve({ ok: false, refusal: answer });
    // 調べるだけの依頼は、通し番号を進めない。
    if (request.op === "asset_verify") return Promise.resolve({ ok: true, view: { ...app.current, ...answer } });
    return Promise.resolve({ ok: true, view: advance(answer) });
  });
  vi.mocked(api.onExternalChange).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onAudioChanged).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onPlayheadMoved).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onMeters).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onCloseRequested).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onProtectionChanged).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onJobChanged).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onJobEnded).mockResolvedValue(vi.fn<() => void>());
  vi.mocked(api.onSamplesChanged).mockResolvedValue(vi.fn<() => void>());
}

/** 音の読み込みが進んだ、とアプリが知らせてきた。 */
export function tellSamples(change: Partial<View>) {
  const changed = advance(change);
  act(() => {
    vi.mocked(api.onSamplesChanged).mock.lastCall?.[0](changed);
  });
}

/** アプリが、依頼なしで守りの状態が変わったと知らせてきた (いまの状態のあとのこととして)。 */
export function tellProtection(protection: Protection, of: View = app.current) {
  const { document, sequence } = of;
  act(() => {
    vi.mocked(api.onProtectionChanged).mock.lastCall?.[0]({ document, sequence, protection });
  });
}

/** アプリの仕事を替える (無ければ null)。画面には知らせない: 知らせは届かないことがある。 */
export function jobBecomes(job: Job | null) {
  const { job: _, ...rest } = app.current;
  app.current = job === null ? rest : { ...rest, job };
}

/** アプリが、進んでいる仕事を知らせてきた (無ければ null)。 */
export function tellJob(job: Job | null) {
  jobBecomes(job);
  act(() => {
    vi.mocked(api.onJobChanged).mock.lastCall?.[0](job === null ? {} : { job });
  });
}

/** 画面が始めた仕事が終わった。通ったなら、`result` は変わるところ (通し番号も進む)。断られたなら、その断り。 */
export function endJob(id: string, request: Request, result: Answer) {
  jobBecomes(null);
  const end: JobEnd = isRefusal(result) ? { id, request, refusal: result } : { id, request, view: advance(result) };
  act(() => {
    vi.mocked(api.onJobEnded).mock.lastCall?.[0](end);
  });
}

/** 窓を閉じようとした (赤いボタン、メニューの Close Window・Quit): アプリが、画面に知らせてきた。 */
export function askToClose() {
  act(() => {
    vi.mocked(api.onCloseRequested).mock.lastCall?.[0]();
  });
}

/** アプリ役の音声の状態と一覧を替える (デバイスが抜かれた、など)。`notify` が true なら、画面にも知らせる。 */
export function audioBecomes(report: AudioReport, notify = true) {
  app.audio = report;
  if (notify) tellAudio(report.status);
}

/** デバイスの一覧を読めなくする (null なら、また読める)。状態 (`audio_status`) は、読めるまま。 */
export function listingFails(refusal: Refusal | null) {
  app.unlisted = refusal;
}

/** アプリが、音声の状態が変わったと知らせてきた。 */
export function tellAudio(status: AudioStatus) {
  vi.mocked(api.onAudioChanged).mock.lastCall?.[0](status);
}

/** アプリから、メーターの値が届く。画面が受け取りはじめる (描いたあとの effect) のを待ってから送る。 */
export async function tellMeters(meters: Meters) {
  await waitFor(() => {
    expect(api.onMeters).toHaveBeenCalled();
  });
  act(() => vi.mocked(api.onMeters).mock.lastCall?.[0](meters));
}

/** 画面が、デバイスの一覧を読んだ回数。 */
export const audioReads = () =>
  vi.mocked(api.execute).mock.calls.filter(([request]) => request.op === "audio_devices").length;

/** これからの依頼への答えを決める。 */
export function answering(answer: Answer | Answering) {
  app.answering = typeof answer === "function" ? answer : () => answer;
}

/**
 * 本物と同じく、前提 (文書と revision) がいまと違う依頼を `stale` で断る答え方。通った依頼は revision を 1 進め、
 * `change` (変わるところ) があれば、それも当てる。{@link answering} に渡す。
 */
export const strictly =
  (change: Partial<View> = {}): Answering =>
  (request, current) =>
    "expected_revision" in request &&
    request.expected_revision === current.revision &&
    request.expected_document === current.document
      ? { ...change, revision: current.revision + 1 }
      : { kind: "stale", message: `revision is ${current.revision}` };

/**
 * 本物と同じく、前提が違う依頼を `stale` で断り、通ったテンポの変更・Undo を中身に当てる答え方 (Undo は `undone` に戻す)。
 * 続けて押した相対的な操作が、どの値を送ったかを確かめるのに使う。{@link answering} に渡す。
 */
export const applying =
  (undone = view().project): Answering =>
  (request, current) => {
    const fresh =
      "expected_revision" in request &&
      request.expected_revision === current.revision &&
      request.expected_document === current.document;
    if (!fresh) return { kind: "stale", message: `revision is ${current.revision}` };
    const revision = current.revision + 1;
    if (request.op !== "dispatch") return {};
    const { command } = request;
    if (command.type === "tempo_set") return { project: { ...current.project, tempo: command.bpm }, revision };
    return command.type === "undo" ? { project: undone, revision } : { revision };
  };

/**
 * 次の依頼 1 つ (読むだけのものは数えない) の答えを、テストが決めた時まで止める。アプリ役は依頼をすぐ実行するが、
 * その応答が画面に届くのが遅れる。戻り値を呼ぶと、止めていた応答が届く。
 */
export function holdNextAnswer() {
  const original = vi.mocked(api.execute).getMockImplementation();
  let deliver: (() => void) | undefined;
  let held = false;
  vi.mocked(api.execute).mockImplementation(async (request) => {
    const outcome = await original?.(request);
    if (!outcome) throw new Error("アプリ役がありません (serve() を先に呼ぶ)");
    if (isRead(request) || held) return outcome;
    held = true;
    await new Promise<void>((resolve) => {
      deliver = resolve;
    });
    return outcome;
  });
  return () => deliver?.();
}

/** CLI が外から変えた: アプリ役の状態を進める。`notify` が false なら、画面にはまだ知らせない。 */
export function external(change: Partial<View>, request: Request, notify = true): View {
  const changed = advance(change);
  if (notify) vi.mocked(api.onExternalChange).mock.lastCall?.[0]({ view: changed, request });
  return changed;
}

/**
 * 画面が送った、音声を読む依頼 (`audio_status` / `audio_devices`) の op。古い順。
 * 読むのは、決めたときだけ: 起動したときに状態を 1 度、設定の欄を開いたときと、新しい出来事が届いたときに一覧を 1 度ずつ。
 * 文書の編集・読み直し・文書の入れ替えでは、1 つも読まない。
 */
export const audioAsked = () =>
  vi
    .mocked(api.execute)
    .mock.calls.map(([request]) => request.op)
    .filter((op) => op === "audio_status" || op === "audio_devices");

/** 画面が送った依頼 (読むだけのものを除く)。古い順。 */
export const requests = () =>
  vi
    .mocked(api.execute)
    .mock.calls.map(([request]) => request)
    .filter((request) => !isRead(request));

/** 画面が送った依頼が、前提にした revision。古い順。 */
export const expectedRevisions = () =>
  requests().map((request) => ("expected_revision" in request ? request.expected_revision : undefined));

/** 最後に送られた依頼の、つまみの合言葉。 */
export function gestureKey() {
  const request = lastRequest();
  return request?.op === "dispatch" ? request.gesture : undefined;
}

/** 画面が読み直した回数 (起動時の 1 回を含む)。 */
export const reads = () => vi.mocked(api.execute).mock.calls.filter(([request]) => request.op === "show").length;

/** 最後に送られた依頼。 */
export const lastRequest = () => requests().at(-1);

/** 最後に送られた Command。 */
export function sent() {
  const request = lastRequest();
  return request?.op === "dispatch" ? request.command : undefined;
}

export async function renderApp() {
  render(<App />);
  await screen.findByRole("heading", { name: "aoto" });
  return userEvent.setup();
}
