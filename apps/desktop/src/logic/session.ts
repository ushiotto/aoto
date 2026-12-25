// 画面全体の状態と、その移り変わり。React にも Tauri にも依存しない。
import type { AudioReport, AudioStatus, Job, PlayheadChange, ProtectionChange, Request, TrackId, View } from "../types";
import { NO_AUDIO, seeListing, seeReport, seeStatus, seeStatusFailure, type AudioSeen, type Listing } from "./audio";
import { requestToCli } from "./cli";
import { NO_DIALOGS, type Dialogs } from "./dialogs";
import type { Delivery } from "./outbox";
import { corrected } from "./playhead";
import { refusalText, reloadsAfter } from "./refusal";
import { believedOf, expecting, openRequest, saveRequest, SHOW, type FileRequest } from "./request";
import type { Slot } from "./slots";

export type { Slot } from "./slots";
import { isNewer, isOlderNotice, isSame, jobSeen, refreshed } from "./viewOrder";

/** 画面下部に出す、最後に実行した操作。 */
export interface LastRun {
  line: string;
  /** CLI など画面の外から実行された */
  external?: boolean;
  error?: string;
  /** この依頼の答えのせいで送らなかった、うしろで待っていた操作の数。 */
  dropped?: number;
}

/** トラックの欄 (画面の右) の、見せている面: デバイスチェーンか、音の行き先 (出力とセンド)。 */
export type PanelFace = "devices" | "routing";

export interface SessionState extends Dialogs {
  view: View | null;
  /** 最後に届いた、再生位置の訂正。答えより先に届くことがあるので、その答えが来るまで取っておく。 */
  moved: PlayheadChange | null;
  last: LastRun;
  /** 答えがなかなか返らない依頼の行。待っていなければ null。 */
  waiting: string | null;
  /** ピアノロールで開いているスロット (トラックとシーンの ID)。画面だけの状態。 */
  selected: Slot | null;
  /** 右の欄を開いているトラック。閉じていれば null。画面だけの状態。 */
  chain: TrackId | null;
  /** 右の欄に見せる面。閉じているあいだは、使わない。 */
  face: PanelFace;
  /** 音声の状態と、最後に読んだデバイスの一覧。プロジェクトの外にあるので、文書が替わっても変わらない。 */
  audio: AudioSeen;
  /** 音声の設定の欄を開いているか。画面だけの状態。文書が替わっても、開いたまま。 */
  preferences: boolean;
  /** ショートカットの一覧を開いているか。画面だけの状態。文書が替わっても、開いたまま。 */
  shortcuts: boolean;
  /** 音声ファイルの一覧を開いているか。画面だけの状態。別の文書に替わったら、閉じる。 */
  assetList: boolean;
  /** 依頼なしで守りの状態が変わったという、いちばん新しい知らせ (いまの表示より古ければ使わない: src/logic/protection.ts)。 */
  told: ProtectionChange | null;
  /** いま進んでいる仕事 (アプリの状態。画面が始めたものとは限らない)。無ければ null。 */
  job: Job | null;
}

export const INITIAL_SESSION: SessionState = {
  view: null,
  moved: null,
  last: { line: requestToCli(SHOW) },
  waiting: null,
  selected: null,
  chain: null,
  face: "devices",
  audio: NO_AUDIO,
  preferences: false,
  shortcuts: false,
  assetList: false,
  ...NO_DIALOGS,
  told: null,
  job: null,
};

/** 音声について、画面に起きること: アプリからの知らせ、読んだ報告、読めなかった状態、一覧の読みの結果、欄の開け閉め。 */
export type AudioNotice =
  | { kind: "audio"; status: AudioStatus }
  | { kind: "heard"; report: AudioReport }
  | { kind: "unheard"; error: string }
  | { kind: "listed"; listing: Listing }
  | { kind: "preferences"; open: boolean };

/** 一覧の開け閉め: ショートカットと、音声ファイル。 */
export interface ListNotice {
  kind: "shortcuts" | "assets";
  open: boolean;
}

export type SessionEvent =
  | { kind: "loaded"; view: View }
  | { kind: "ran"; line: string; view: View; dropped: number }
  | { kind: "failed"; line: string; error: string; dropped: number }
  | { kind: "waiting"; request: Request }
  | { kind: "external"; view: View; request: Request }
  | { kind: "samples"; view: View }
  | { kind: "moved"; change: PlayheadChange }
  | { kind: "selected"; at: Slot }
  | { kind: "chain"; track: TrackId | null; face?: PanelFace }
  | ListNotice
  | { kind: "dialog"; change: Partial<Dialogs> }
  | { kind: "protection"; change: ProtectionChange }
  | { kind: "job"; job: Job | null }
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
  const { selected, chain, assetList } = sameDocument ? state : { selected: null, chain: null, assetList: false };
  return { ...state, view: corrected(view, state.moved), last, selected, chain, assetList };
}

/**
 * 頼んだ依頼への答えを採る。調べるだけの依頼 (`asset_verify`) は通し番号を進めないので、いま出しているのと同じ番号の答えも
 * 捨てない: プロジェクトは同じなので描き直さず、ディスクの上のファイルの状態と、頼んだ行だけを採る。
 */
function answer(state: SessionState, view: View, last: LastRun): SessionState {
  if (state.view === null || !isSame(view, state.view)) return show(state, view, last);
  return { ...state, view: refreshed(state.view, view), last };
}

/**
 * 届いた表示から、進んでいる仕事を採る。進み具合は、通し番号が同じでも変わるので、いま出しているのと同じ番号の表示からも
 * 採る (古い表示からは採らない)。知らせ (`job_changed`) が届かなくても、出している仕事と、やめるボタンが合う。
 */
function working(state: SessionState, view: View): SessionState {
  if (state.view !== null && isNewer(state.view, view)) return state;
  const job = jobSeen(state.job, view);
  return job === state.job ? state : { ...state, job };
}

/** 送らなかった操作の数を、行に添える (無ければ添えない)。 */
const withDropped = (last: LastRun, dropped: number): LastRun => (dropped > 0 ? { ...last, dropped } : last);

/**
 * 音声の報告を採る (`audio_*` への答えに入っている)。表示の新しさ (通し番号) とは別に、音声の状態の番号で決める。
 */
function hearing(state: SessionState, report: AudioReport | undefined): SessionState {
  const audio = seeReport(state.audio, report);
  return audio === state.audio ? state : { ...state, audio };
}

export function sessionReducer(state: SessionState, event: SessionEvent): SessionState {
  switch (event.kind) {
    case "loaded":
      return show(working(state, event.view), event.view, state.last);
    case "ran": {
      // 答えが返った。もう待っていない。
      const answered = { ...hearing(working(state, event.view), event.view.audio), waiting: null };
      const shown = answer(answered, event.view, withDropped({ line: event.line }, event.dropped));
      // もっと新しい表示が出ていて、この答えを描かなくても、送らなかった操作があったことは知らせる。
      return shown === answered ? { ...answered, last: withDropped(state.last, event.dropped) } : shown;
    }
    case "failed":
      // 断りには通し番号が無い。遅れて届いても、その依頼の行と一緒に出す (表示は変えない)。
      return {
        ...state,
        waiting: null,
        last: withDropped({ line: event.line, error: event.error }, event.dropped),
      };
    case "waiting":
      return { ...state, waiting: requestToCli(event.request) };
    case "external":
      return show(working(state, event.view), event.view, { line: requestToCli(event.request), external: true });
    case "samples":
      // 誰かの操作ではないので、下の帯の行は変えない。
      return show(state, event.view, state.last);
    case "moved":
      return {
        ...state,
        moved: event.change,
        view: state.view === null ? null : corrected(state.view, event.change),
      };
    case "selected":
      // 右の欄は、開いていれば、選んだトラックについていく (面は同じまま)。
      return { ...state, selected: event.at, chain: state.chain === null ? null : event.at.track };
    case "chain":
      return { ...state, chain: event.track, face: event.face ?? state.face };
    case "shortcuts":
      return { ...state, shortcuts: event.open };
    case "assets":
      return { ...state, assetList: event.open };
    case "dialog":
      return { ...state, ...event.change };
    case "protection":
      // 逆の順に届いた古い知らせで、新しい知らせ (警告) を消さない。
      return isOlderNotice(event.change, state.told) ? state : { ...state, told: event.change };
    case "job":
      return { ...state, job: event.job };
    case "audio": {
      const audio = seeStatus(state.audio, event.status);
      return audio === state.audio ? state : { ...state, audio };
    }
    case "heard":
      return hearing(state, event.report);
    case "unheard":
      return { ...state, audio: seeStatusFailure(state.audio, event.error) };
    case "listed": {
      const audio = seeListing(state.audio, event.listing);
      return audio === state.audio ? state : { ...state, audio };
    }
    case "preferences":
      return { ...state, preferences: event.open };
    default:
      return event satisfies never;
  }
}

/**
 * 送った依頼の結果を、画面に起こすことにする: 状態に伝える出来事と、アプリのいまの状態を読み直すかどうか。
 * 送らなかった依頼 (前の依頼が読み直しになった、文書が替わった) は、何も起こさない: 送らなかったことは、
 * そうさせた依頼の結果 (`dropped`) が知らせる。
 *
 * 断られたら、その依頼の行と一緒に理由を出す。前提が違っていた (`stale`) などで読み直すときも、依頼は送り直さない
 * (src/logic/refusal.ts)。
 */
export function reportOf(delivery: Delivery): { event: SessionEvent; reload: boolean } | null {
  if (!delivery.sent) return null;
  const { request, outcome, dropped } = delivery;
  const line = requestToCli(request);
  if (!outcome.ok) {
    return {
      event: { kind: "failed", line, error: refusalText(outcome.refusal), dropped },
      reload: reloadsAfter(outcome.refusal),
    };
  }
  // 読んだだけの表示は、最後の操作の行を変えない。
  const event: SessionEvent =
    request.op === "show" ? { kind: "loaded", view: outcome.view } : { kind: "ran", line, view: outcome.view, dropped };
  return { event, reload: false };
}

/** 下の帯に出す行: 答えを待っている依頼があればその行、なければ最後の操作の行。 */
export function statusLine(state: Pick<SessionState, "last" | "waiting">): string {
  return state.waiting ?? state.last.line;
}

/** 画面下部の右端に出す結果。 */
export function statusText({ last, waiting }: Pick<SessionState, "last" | "waiting">): string {
  if (waiting !== null) return "応答待ち…";
  const result = last.error ?? (last.external === true ? "ok · CLI から" : "ok");
  return last.dropped === undefined ? result : `${result} · 待っていた操作 ${last.dropped} 件は送っていません`;
}

/** 文書を入れ替える・保存する操作。依頼 1 つになる ({@link fileRequestFor})。 */
export type DocumentAction = "new" | "open" | "save" | "save_as";

/**
 * ファイルの操作。`close` (窓を閉じる = アプリを終える) は、保存していない変更や送り終えていない操作を確かめてから、
 * 終える依頼を送る (src/logic/close.ts)。
 */
export type FileAction = DocumentAction | "close";

/** ファイルの操作すべて。 */
export const FILE_ACTIONS: readonly FileAction[] = ["new", "open", "save", "save_as", "close"];

/** ファイル操作の途中で人に尋ねること。 */
export interface FilePrompts {
  confirmDiscard: () => Promise<boolean>;
  pickFileToOpen: () => Promise<string | null>;
  pickFileToSave: (current: string | null) => Promise<string | null>;
}

/**
 * ファイル操作を、アプリに送る依頼にする。途中でやめたら null。
 * 保存していない変更があるときに新規・開くをするなら、先に捨ててよいか確かめる。
 *
 * 依頼には、確かめたときの状態 (`current` の文書と revision) を前提として添える。ファイルを選んでいるあいだに
 * CLI が編集したり別の文書に替えたりしていたら、アプリは何も捨てずに断る (確かめていない変更を捨てない)。
 *
 * 保存先は、いつも場所を書いて送る (「いま開いているファイルに」とは頼まない)。別のクライアントが保存先を変えても
 * revision は変わらないので、場所を書かないと、見ていたのと別のファイルに書くことがある。
 *
 * 保存は、「上書きする」とは言わずに送る: 保存先に、知らない中身のファイルがあれば、アプリが断る (保存ダイアログが
 * 「置き換えますか」と確かめていても、確かめたあとで別のファイルが作られているかもしれない)。断られたら、そこにある版を
 * 見せて、置き換えるかを選んでもらう (src/logic/conflict.ts)。
 */
export async function fileRequestFor(
  action: DocumentAction,
  current: View,
  prompts: FilePrompts,
): Promise<FileRequest | null> {
  if ((action === "new" || action === "open") && current.dirty && !(await prompts.confirmDiscard())) return null;
  if (action === "new") return { op: "new", ...expecting(believedOf(current)) };
  if (action === "open") {
    const path = await prompts.pickFileToOpen();
    return path === null ? null : openRequest(current, path);
  }
  const path = action === "save" && current.path !== null ? current.path : await prompts.pickFileToSave(current.path);
  return path === null ? null : saveRequest(current, path);
}
