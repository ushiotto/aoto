// 画面全体の状態と、その移り変わり。React にも Tauri にも依存しない。
import type { AudioReport, AudioStatus, PlayheadChange, ProtectionChange, Request, View } from "../types";
import { changedBy, NOTHING_ASIDE, working, type Aside } from "./aside";
import { checkedAfter, resultIn, stillChecked, type Checked } from "./assetCheck";
import { NO_AUDIO, seeListing, seeReport, seeStatus, seeStatusFailure, type AudioSeen, type Listing } from "./audio";
import { requestToCli } from "./cli";
import { NO_DIALOGS, type Dialogs } from "./dialogs";
import { corrected } from "./playhead";
import { drawnIn, landedAt, NOTHING_PICKED, pick, pickedIn, repicked, type PickEvent, type Picked } from "./picked";

export type { RecordingNotice } from "./recording";
export type { Chosen, HostId, Lifted, PanelFace, Slot, StripFold } from "./picked";
import { recordingAfter, type Heard, type RecordingNotice } from "./recording";
import { completed, isNewer, isOlderNotice, isSame, refreshed } from "./viewOrder";

/** 画面下部に出す、最後に実行した操作。 */
export interface LastRun {
  line: string;
  /** CLI など画面の外から実行された */
  external?: boolean;
  error?: string;
  /** この依頼の答えのせいで送らなかった、うしろで待っていた操作の数。 */
  dropped?: number;
}

export interface SessionState extends Dialogs, Picked, Aside {
  view: View | null;
  /**
   * クリップの欄に出す表示。開いているクリップの中身がそろっていれば `view` そのもの。同じクリップの新しい中身を待つあいだは、前の
   * 中身のままの表示 (欄は消えず、掴んでいるものも放さない)。どちらも無ければ null。
   */
  drawn: View | null;
  /** 開いているクリップを読めない理由。読めているか、まだ分からなければ null。 */
  unopened: string | null;
  /** 最後に届いた、再生位置の訂正。答えより先に届くことがあるので、その答えが来るまで取っておく。 */
  moved: PlayheadChange | null;
  last: LastRun;
  /** 答えがなかなか返らない依頼の行。待っていなければ null。 */
  waiting: string | null;
  /** 音声の状態と、最後に読んだデバイスの一覧。プロジェクトの外にあるので、文書が替わっても変わらない。 */
  audio: AudioSeen;
  /** 音声の設定の欄を開いているか。画面だけの状態。文書が替わっても、開いたまま。 */
  preferences: boolean;
  /** ショートカットの一覧を開いているか。画面だけの状態。文書が替わっても、開いたまま。 */
  shortcuts: boolean;
  /** 音声ファイルの一覧を開いているか。画面だけの状態。別の文書に替わったら、閉じる。 */
  assetList: boolean;
  /** 音を探す欄を開いているか。画面だけの状態。右の欄と同じ場所に出るので、どちらか 1 つ。文書が替わっても、開いたまま。 */
  browser: boolean;
  /** 録ったテイクの一覧を開いているか。画面だけの状態。文書が替わっても、開いたまま (テイクは、文書の外にある)。 */
  takeList: boolean;
  /** 音を書き出すダイアログを開いているか。画面だけの状態。別の文書に替わったら、閉じる。 */
  exportOpen: boolean;
  /** `view` より新しい、録音の知らせ (無ければ null)。`view` の録音のところは、もうこれにしてある。 */
  heard: Heard | null;
  /** この起動のあいだに片づけた録音の結果 (テイクの名前)。あとから届いた知らせで、前に片づけたものが戻ってこない。新しいものから 64 個。 */
  putAway: readonly string[];
  /** 依頼なしで守りの状態が変わったという、いちばん新しい知らせ (いまの表示より古ければ使わない: src/logic/protection.ts)。 */
  told: ProtectionChange | null;
  /** 音声ファイルを中身まで確かめた、いちばん新しい結果 (いまの表示に当てはまるものだけ: src/logic/assetCheck.ts)。 */
  checked: Checked | null;
}

export const INITIAL_SESSION: SessionState = {
  view: null,
  drawn: null,
  unopened: null,
  moved: null,
  last: { line: requestToCli({ op: "show" }) },
  waiting: null,
  ...NOTHING_PICKED,
  ...NOTHING_ASIDE,
  audio: NO_AUDIO,
  preferences: false,
  shortcuts: false,
  assetList: false,
  browser: false,
  takeList: false,
  exportOpen: false,
  heard: null,
  putAway: [],
  ...NO_DIALOGS,
  told: null,
  checked: null,
};

/** 音声について、画面に起きること: アプリからの知らせ、読んだ報告、読めなかった状態、一覧の読みの結果、欄の開け閉め。 */
export type AudioNotice =
  | { kind: "audio"; status: AudioStatus }
  | { kind: "heard"; report: AudioReport }
  | { kind: "unheard"; error: string }
  | { kind: "listed"; listing: Listing }
  | { kind: "preferences"; open: boolean };

/** 一覧と欄の開け閉め: ショートカット、音声ファイル、テイク、音を探す欄、音の書き出し。 */
export interface ListNotice {
  kind: "shortcuts" | "assets" | "takes" | "browser" | "export";
  open: boolean;
}

export type SessionEvent =
  | { kind: "loaded"; view: View }
  /** `line` が null なら、下の帯の行も結果も、前の操作のまま (欄がひとりでに読んだもの)。 */
  | { kind: "ran"; line: string | null; request?: Request; view: View; dropped: number }
  | { kind: "failed"; line: string | null; error: string; dropped: number }
  | { kind: "waiting"; request: Request }
  | { kind: "external"; view: View; request: Request }
  | { kind: "samples"; view: View }
  /** 開いたクリップを読んだ答えと、読めない理由 (src/logic/openClip.ts)。 */
  | { kind: "opened"; view: View }
  | { kind: "unopened"; why: string | null }
  | { kind: "moved"; change: PlayheadChange }
  | PickEvent
  | ListNotice
  | { kind: "dialog"; change: Partial<Dialogs> }
  | { kind: "protection"; change: ProtectionChange }
  | ({ kind: "job" } & Pick<Aside, "job" | "scan" | "exporting">)
  | RecordingNotice
  | AudioNotice;

/**
 * 届いた表示を採る。いま表示しているものより新しくなければ、何も変えない ({@link isNewer}):
 * 応答とイベントは、アプリが実行した順に届くとは限らず、古い表示で新しい表示を上書きしてはいけない。
 * 捨てた表示に付いていた行 (`last`) も出さない (下の帯は、いちばん新しい操作を出す)。
 *
 * 別の文書に替わったら (新規・開く)、開いていたクリップは閉じる。ID は文書ごとに数え直されるので、
 * 前の文書の ID を、替わった先の文書に当てない。デバイスチェーンの欄も、同じ理由で閉じる。
 */
function show(state: SessionState, view: View, last: LastRun): SessionState {
  if (!isNewer(view, state.view)) return state;
  const sameDocument = state.view?.document === view.document;
  const picked = pickedIn(state, view.project, sameDocument ? (state.view?.project ?? null) : null);
  const assetList = sameDocument && state.assetList;
  const exportOpen = sameDocument && state.exportOpen;
  const checked = stillChecked(state.checked, state.view, view);
  return { ...state, view: corrected(view, state.moved), last, ...picked, assetList, exportOpen, checked };
}

/**
 * 頼んだ依頼への答えを採る。調べるだけの依頼 (`asset_verify`) は通し番号を進めないので、いま出しているのと同じ番号の答えも
 * 捨てない: プロジェクトは同じなので描き直さず、ディスクの上のファイルの状態と、頼んだ行だけを採る。
 */
function answer(state: SessionState, view: View, last: LastRun): SessionState {
  if (state.view === null || !isSame(view, state.view)) return show(state, view, last);
  return { ...state, view: refreshed(state.view, view), last, checked: stillChecked(state.checked, state.view, view) };
}

/** 通った依頼 `request` で、確かめた結果を新しくする: 直したかもしれないファイルの結果は忘れ、答えにある結果は、当てはまれば採る。 */
function checking(state: SessionState, request: Request | undefined, view: View): SessionState {
  if (request === undefined) return state;
  const found = resultIn(view);
  const checked =
    found === null || state.view === null
      ? checkedAfter(state.checked, request)
      : stillChecked(found, view, state.view);
  return checked === state.checked ? state : { ...state, checked };
}

/** 送らなかった操作の数を、行に添える (無ければ添えない)。 */
const withDropped = (last: LastRun, dropped: number): LastRun => (dropped > 0 ? { ...last, dropped } : last);

const withAudio = (state: SessionState, audio: AudioSeen): SessionState =>
  audio === state.audio ? state : { ...state, audio };

/**
 * 音声の報告を採る (`audio_*` への答えに入っている)。表示の新しさ (通し番号) とは別に、音声の状態の番号で決める。
 */
const hearing = (state: SessionState, report?: AudioReport) => withAudio(state, seeReport(state.audio, report));

/** 出来事が運んできた、録音の状態のあるもの。 */
function toldBy(event: SessionEvent): Heard | null {
  if (event.kind === "recording") return event.change;
  return "view" in event ? event.view : null;
}

/** 出来事 1 つを採る。録音の進みは、どの表示からも採り、いつも、いちばん新しいものを出す。 */
export function sessionReducer(state: SessionState, event: SessionEvent): SessionState {
  const next = reduce(state, event);
  const { view, heard } = recordingAfter(state, next.view, toldBy(event));
  const drawn = drawnIn(view, next.selected, state.drawn);
  const isSettled = heard === next.heard && view === next.view && drawn === next.drawn;
  return isSettled ? next : { ...next, heard, view, drawn };
}

function reduce(state: SessionState, event: SessionEvent): SessionState {
  switch (event.kind) {
    case "loaded":
      return show(working(state, event.view), event.view, state.last);
    case "ran": {
      // 答えが返った。もう待っていない。
      const answered = { ...hearing(working(state, event.view), event.view.audio), waiting: null };
      const last = withDropped(event.line === null ? state.last : { line: event.line }, event.dropped);
      const drawn = answer(answered, event.view, last);
      const shown = checking(drawn, event.request, event.view);
      // もっと新しい表示が出ていて、この答えを描かなくても、送らなかった操作があったことは知らせる。
      if (drawn === answered) return { ...shown, last: withDropped(state.last, event.dropped) };
      // 選択は、置いたクリップについていく。断られたら、動かない。
      const landed = landedAt(event.request, event.view);
      return landed === null ? shown : { ...shown, ...pick(shown, { kind: "selected", at: landed }) };
    }
    case "failed": {
      // 断りには通し番号が無い。遅れて届いても、その依頼の行と一緒に出す (表示は変えない)。
      const { line, error, dropped } = event;
      return { ...state, waiting: null, last: withDropped(line === null ? state.last : { line, error }, dropped) };
    }
    case "waiting":
      return { ...state, waiting: requestToCli(event.request) };
    case "external": {
      const last = { line: requestToCli(event.request), external: true };
      const known = working(changedBy(state, event.request), event.view);
      return checking(show(known, event.view, last), event.request, event.view);
    }
    case "samples":
      // 誰かの操作ではないので、下の帯の行は変えない。
      return show(state, event.view, state.last);
    case "opened":
      return isNewer(event.view, state.view)
        ? show(working(state, event.view), event.view, state.last)
        : { ...state, view: state.view && completed(state.view, event.view) };
    case "unopened":
      return { ...state, unopened: event.why };
    case "moved":
      return { ...state, moved: event.change, view: state.view && corrected(state.view, event.change) };
    case "selected":
    case "lifted":
    case "song":
      return repicked(state, event);
    case "chain":
      return { ...state, ...pick(state, event), browser: event.host === null && state.browser };
    case "browser":
      return { ...state, browser: event.open, chain: event.open ? null : state.chain };
    case "shortcuts":
      return { ...state, shortcuts: event.open };
    case "assets":
      return { ...state, assetList: event.open };
    case "takes":
      return { ...state, takeList: event.open };
    case "export":
      return { ...state, exportOpen: event.open };
    case "recording":
      return state;
    case "put_away":
      return { ...state, putAway: [...state.putAway, event.take].slice(-64) };
    case "dialog":
      return { ...state, ...event.change };
    case "protection":
      // 逆の順に届いた古い知らせで、新しい知らせ (警告) を消さない。
      return isOlderNotice(event.change, state.told) ? state : { ...state, told: event.change };
    case "job":
      return { ...state, job: event.job, scan: event.scan, exporting: event.exporting };
    case "audio":
      return withAudio(state, seeStatus(state.audio, event.status));
    case "heard":
      return hearing(state, event.report);
    case "unheard":
      return { ...state, audio: seeStatusFailure(state.audio, event.error) };
    case "listed":
      return withAudio(state, seeListing(state.audio, event.listing));
    case "preferences":
      return { ...state, preferences: event.open };
    default:
      return event satisfies never;
  }
}
