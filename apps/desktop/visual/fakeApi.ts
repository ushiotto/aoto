// スクリーンショット用のビルドで、src/api.ts の代わりに読み込まれる (visual/vite.config.ts)。
// モデルは持たない: 送られた Command が台本 (window.aotoStage.steps) の次の手なら、台本に書いてある結果を返す。
// 結果は Rust のモデルが作ったもの (crates/aoto-harness/tests/gui_scripts.rs)。
import { isAudio, isJob, type AudioRequest, type DocumentRequest, type JobRequest } from "./fakeOps";
import type * as Api from "../src/api";
import { requestToCli, toCli } from "../src/logic/cli";
import type { Outcome } from "../src/logic/refusal";
import type { ClipRequest, ReadRequest } from "../src/logic/request";
import { createOpened, createSentSongs, summarize } from "../src/test/summary";
import type { FailureKind, Meter, Meters, ReadAnswer, Request, View } from "../src/types";
import type { Stage, WholeView } from "./stage";

function stage(): Stage {
  const current = window.aotoStage;
  if (!current) throw new Error("window.aotoStage がありません。visual/app.ts の open() でページを開いてください。");
  return current;
}

/** アプリ本体と同じく、断りは種類つきで返す。 */
const refuse = (kind: FailureKind, message: string): Promise<Outcome> =>
  Promise.resolve({ ok: false, refusal: { kind, message } });

const SILENCE: Meter = { peak_db: [null, null], rms_db: [null, null], samples_over_0db: 0, samples_not_finite: 0 };

/** 何かが鳴っていれば、台本のメーター (エンジンが測ったもの)。止まっていれば無音。録音の入力は、別に測る。 */
function metersNow(current: Stage): Meters {
  const sounding = (current.view.playhead.slots ?? []).length > 0;
  return {
    ...(sounding ? current.meters : { tracks: [], master: SILENCE, reductions: [] }),
    ...(current.input && { input: current.input }),
  };
}

/** 画面のメーターへの知らせ先。状態が変わるたびに、そのときの値を 1 度届ける (撮る画像が、時刻によって変わらない)。 */
let hearMeters: (meters: Meters) => void = () => {};

/** 進んでいる仕事を画面に知らせる (アプリ本体では、刻みが知らせる。答えの `job` は、画面は読まない)。 */
let hearJob: Parameters<typeof Api.onJobChanged>[0] = () => {};
const tellJob = ({ view: { job, scan, export: exporting } }: Stage) => {
  hearJob({ ...(job && { job }), ...(scan && { scan }), ...(exporting && { export: exporting }) });
};

/** 画面に渡した中身の覚え。 */
const opened = createOpened();
const songs = createSentSongs();
const summarized = ({ view }: Stage): View => ({ ...view, project: summarize(view.project, null) });

/** 画面に渡す表示: アプリ本体と同じく、クリップは要約で、中身は、開いているクリップが変わったときだけ。 */
const given = (current: Stage): View => opened.show(summarized(current));

/** 依頼が通った: 通し番号を 1 進めて、いまの状態を置き換える (アプリ本体と同じ)。 */
function accept(current: Stage, change: Partial<WholeView>): Promise<Outcome> {
  current.view = { ...current.view, ...change, sequence: String(BigInt(current.view.sequence) + 1n) };
  hearMeters(metersNow(current));
  return Promise.resolve({ ok: true, view: given(current) });
}

/** 依頼の前提 (見ていた文書と revision) が、いまと同じか。画面からの依頼には、必ず両方が付いている。 */
function expectsCurrent(request: DocumentRequest, view: WholeView): boolean {
  return request.expected_document === view.document && request.expected_revision === view.revision;
}

const replaces = (request: Request) => request.op === "new" || request.op === "open" || request.op === "recover";

/** 同じ出どころの、次の文書の名前 (`<出どころ>.<世代>` の世代を 1 つ進める)。 */
function nextDocument(view: WholeView): string {
  const [origin = "", generation = "0"] = view.document.split(".");
  return `${origin}.${BigInt(generation) + 1n}`;
}

/**
 * 音声の依頼に、音声の台本のとおりに答える。読むだけの依頼には、いまの状態と一覧を返す。
 * 音声の報告は、その答えにだけ添える (アプリ本体と同じく、いまの表示には残さない)。
 */
function answerAudio(current: Stage, request: AudioRequest): Promise<Outcome> {
  const heard = (): Promise<Outcome> =>
    Promise.resolve({ ok: true, view: { ...given(current), audio: current.audio } });
  if (request.op === "audio_status" || request.op === "audio_devices" || request.op === "midi_status") return heard();
  if (!current.lenient) {
    const [next] = current.audioSteps;
    if (!next || requestToCli(next.request) !== requestToCli(request)) {
      return refuse(
        "rejected",
        `音声の台本に無い依頼です: ${JSON.stringify(request)} (次の手: ${JSON.stringify(next?.request ?? null)})。src-tauri/src/audio_tests.rs の台本に足して scripts/update-visual.sh を実行してください。`,
      );
    }
    current.audioSteps.shift();
    if ("error" in next) return refuse("audio", next.error);
    current.audio = next.report;
  }
  // 設定と開き直しは、通し番号を 1 つ使う。
  return accept(current, {}).then(heard);
}

/** 台本にある、読み込んである音の波形の絵。 */
function readBy(current: Stage, request: ReadRequest): ReadAnswer | null {
  const { document, revision } = current.view;
  // 頼まれた範囲のものだけを答える。全体の絵は、範囲のものより前にある。
  const { asset, part } = request;
  const found = current.outlines.find(
    ({ asset: of, span }) =>
      typeof asset !== "number" && of === asset.id && (!part || (span.start === part.start && span.end === part.end)),
  );
  return found === undefined ? null : { document, revision, sample_outline: found };
}

/** 開いたクリップを読んだ答え。 */
function clipBy(current: Stage, { scene }: ClipRequest): Outcome {
  return opened.read(summarized(current), typeof scene === "object" && "clip" in scene ? scene.clip : null);
}

/** 文書の台本に、次の手としてある依頼には、本物のアプリの答えをそのまま返す (同じ依頼は、同じ CLI の行になる)。 */
function answerScripted(current: Stage, request: DocumentRequest | JobRequest): Promise<Outcome> | null {
  const [scripted] = current.documentSteps;
  if (!scripted || requestToCli(scripted.request) !== requestToCli(request)) return null;
  // 機能地図では、同じ一覧を何度も開く。
  const lists = request.op === "take_list" || request.op === "preset_list" || request.op === "sound_search";
  if (!(current.lenient && lists)) current.documentSteps.shift();
  if ("refusal" in scripted) return Promise.resolve({ ok: false, refusal: scripted.refusal });
  current.view = scripted.view;
  tellJob(current);
  return Promise.resolve({ ok: true, view: given(current) });
}

function answer(current: Stage, request: DocumentRequest): Promise<Outcome> {
  if (!expectsCurrent(request, current.view)) {
    return refuse(
      "stale",
      `画面が、見ていた文書と revision を添えずに (または違うものを添えて) 依頼を送りました: ${JSON.stringify(request)}。依頼は src/logic/request.ts で組み立ててください。`,
    );
  }
  const scripted = answerScripted(current, request);
  if (scripted) return scripted;
  // 終える: アプリ本体と同じく、保存していない変更があれば、捨てると言わないかぎり断る。通っても、何も変わらない
  // (本物は、ここで終わる)。
  if (request.op === "quit") {
    return current.view.dirty && !request.discard
      ? refuse("unsaved", "the project has unsaved changes")
      : accept(current, {});
  }
  // 新規・開くのあとは、別の文書 (アプリ本体と同じく、世代が 1 つ進んだ名前になる)。
  if (current.lenient) return accept(current, replaces(request) ? { document: nextDocument(current.view) } : {});
  if (request.op === "save") return accept(current, { path: request.path ?? current.view.path, dirty: false });
  if (request.op !== "dispatch") return refuse("rejected", `台本に無い依頼です: ${request.op}`);
  const [next] = current.steps;
  // 同じ Command は、同じ CLI の行になる (項目の順によらない)。
  if (!next || toCli(next.command) !== toCli(request.command)) {
    return refuse(
      "rejected",
      `台本に無い Command です: ${JSON.stringify(request.command)} (次の手: ${JSON.stringify(next?.command ?? null)})。crates/aoto-harness/tests/gui_scripts.rs の台本に足して scripts/update-visual.sh を実行してください。`,
    );
  }
  current.steps.shift();
  if ("error" in next) return refuse("rejected", next.error);
  // 再生 (起動・停止) は project の revision を進めず、未保存にもしない。
  const edited = next.revision !== current.view.revision;
  return accept(current, {
    project: next.project,
    revision: next.revision,
    runtime: next.runtime,
    playhead: next.playhead,
    refused_routes: next.refused_routes ?? [],
    refused_adds: next.refused_adds ?? [],
    dropped_macro_targets: next.dropped_macro_targets ?? [],
    refused_keys: next.refused_keys ?? [],
    dirty: current.view.dirty || edited,
  });
}

/** 依頼への答え。曲の並びは、どれにも付いている。 */
function performed(request: Request): Promise<Outcome> {
  const current = stage();
  if (request.op === "show") return Promise.resolve({ ok: true, view: given(current) });
  if (request.op === "clip_detail" || request.op === "line_detail" || request.op === "sample_outline")
    return refuse("rejected", `${request.op} は、read で送ってください。`);
  current.received.push(request);
  if (isJob(request)) {
    return (
      answerScripted(current, request) ??
      refuse(
        "rejected",
        `文書の台本に無い依頼です: ${request.op}。crates/aoto-harness/tests/gui_dialogs.rs の台本に足して scripts/update-visual.sh を実行してください。`,
      )
    );
  }
  return isAudio(request) ? answerAudio(current, request) : answer(current, request);
}

const fake: typeof Api = {
  onExternalChange: () => Promise.resolve(() => {}),
  onAudioChanged: () => Promise.resolve(() => {}),
  onMidiChanged: () => Promise.resolve(() => {}),
  onPlayheadMoved: () => Promise.resolve(() => {}),
  onProtectionChanged: () => Promise.resolve(() => {}),
  onJobChanged(handler) {
    hearJob = handler;
    tellJob(stage());
    return Promise.resolve(() => {});
  },
  onRecordingChanged: () => Promise.resolve(() => {}),
  onJobEnded: () => Promise.resolve(() => {}),
  onSamplesChanged: () => Promise.resolve(() => {}),
  onMeters(handler) {
    hearMeters = handler;
    handler(metersNow(stage()));
    return Promise.resolve(() => {});
  },
  // 撮影では、窓を閉じる操作はキー (⌘W) から始める。アプリからの知らせは来ない。
  onCloseRequested: () => Promise.resolve(() => {}),

  // 曲の並びは、アプリ本体と同じく、変わったときと、読み直したときにだけ付く。
  execute: async (request) => songs.answer(await performed(request), request.op === "show"),

  async readClip(request) {
    const kept = songs.answer(clipBy(stage(), request));
    await window.aotoHoldRead?.();
    return kept;
  },
  // 線を開く欄は、まだない (#50)。
  readLine: () => Promise.reject(new Error("撮影では、曲の時間の線は開きません。")),
  read: (request) => Promise.resolve(readBy(stage(), request)),

  pickFileToOpen: () => Promise.resolve("/Users/demo/Music/other.aoto"),
  pickFileToSave: (current) => Promise.resolve(current ?? "/Users/demo/Music/untitled.aoto"),
  pickFileToExport: () => Promise.resolve("/Users/demo/Music/night drive.wav"),
  pickNewFolder: () => Promise.resolve("/Users/demo/Music/night drive stems"),
  pickAudioFile: () => Promise.resolve("/Users/demo/Music/samples/kick.wav"),
  pickFolder: () => Promise.resolve("/Users/demo/Music/shared"),
  confirmDiscard: () => Promise.resolve(true),
};

export const {
  onExternalChange,
  onAudioChanged,
  onMidiChanged,
  onPlayheadMoved,
  onProtectionChanged,
  onJobChanged,
  onJobEnded,
  onRecordingChanged,
  onSamplesChanged,
  onMeters,
  onCloseRequested,
  execute,
  readClip,
  readLine,
  read,
  pickFileToOpen,
  pickFileToSave,
  pickFileToExport,
  pickNewFolder,
  pickAudioFile,
  pickFolder,
  confirmDiscard,
} = fake;
