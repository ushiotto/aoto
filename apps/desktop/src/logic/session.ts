// 画面全体の状態と、その移り変わり。React にも Tauri にも依存しない。
import type { AudioReport, AudioStatus, FileIdentity, Protection, Refusal, Request, View } from "../types";
import { NO_AUDIO, seeListing, seeReport, seeStatus, seeStatusFailure, type AudioSeen, type Listing } from "./audio";
import { requestToCli } from "./cli";
import { NOT_CLOSING, type CloseState } from "./close";
import type { Delivery } from "./outbox";
import { refusalText, reloadsAfter } from "./refusal";
import { believedOf, expecting, SHOW, type FileRequest } from "./request";
import type { Slot } from "./slots";

export type { Slot } from "./slots";
import { isNewer } from "./viewOrder";

/** 画面下部に出す、最後に実行した操作。 */
export interface LastRun {
  line: string;
  /** CLI など画面の外から実行された */
  external?: boolean;
  error?: string;
  /** この依頼の答えのせいで送らなかった、うしろで待っていた操作の数。 */
  dropped?: number;
  /** この依頼が、保存の競合として断られたなら、その保存先と、そのときディスクにあった版。 */
  conflict?: SaveConflict;
}

/**
 * 断られた保存: 保存先と、そのときディスクにあった版の指紋。
 *
 * 断りが下の帯に出ているあいだに、同じ場所へもう 1 度保存すると、「この版を、確かめたうえで置き換える」として送る
 * ({@link fileRequestFor})。アプリは、ファイルがいまもその版のときだけ置き換える。ほかの操作を挟めば、消える。
 */
export interface SaveConflict {
  path: string;
  found: FileIdentity;
}

export interface SessionState {
  view: View | null;
  last: LastRun;
  /** 答えがなかなか返らない依頼の行。待っていなければ null。 */
  waiting: string | null;
  /** ピアノロールで開いているスロット (トラックとシーンの ID)。画面だけの状態。 */
  selected: Slot | null;
  /** 音声の状態と、最後に読んだデバイスの一覧。プロジェクトの外にあるので、文書が替わっても変わらない。 */
  audio: AudioSeen;
  /** 音声の設定の欄を開いているか。画面だけの状態。文書が替わっても、開いたまま。 */
  preferences: boolean;
  /** ショートカットの一覧を開いているか。画面だけの状態。文書が替わっても、開いたまま。 */
  shortcuts: boolean;
  /** 窓を閉じる手順の、いまの段 (src/logic/close.ts)。文書が替わっても続く。 */
  closing: CloseState;
}

export const INITIAL_SESSION: SessionState = {
  view: null,
  last: { line: requestToCli(SHOW) },
  waiting: null,
  selected: null,
  audio: NO_AUDIO,
  preferences: false,
  shortcuts: false,
  closing: NOT_CLOSING,
};

/** 音声について、画面に起きること: アプリからの知らせ、読んだ報告、読めなかった状態、一覧の読みの結果、欄の開け閉め。 */
export type AudioNotice =
  | { kind: "audio"; status: AudioStatus }
  | { kind: "heard"; report: AudioReport }
  | { kind: "unheard"; error: string }
  | { kind: "listed"; listing: Listing }
  | { kind: "preferences"; open: boolean };

export type SessionEvent =
  | { kind: "loaded"; view: View }
  | { kind: "ran"; line: string; view: View; dropped: number }
  | { kind: "failed"; line: string; error: string; dropped: number; conflict?: SaveConflict }
  | { kind: "waiting"; request: Request }
  | { kind: "external"; view: View; request: Request }
  | { kind: "selected"; at: Slot }
  | { kind: "shortcuts"; open: boolean }
  | { kind: "closing"; state: CloseState }
  | AudioNotice;

/**
 * 届いた表示を採る。いま表示しているものより新しくなければ、何も変えない ({@link isNewer}):
 * 応答とイベントは、アプリが実行した順に届くとは限らず、古い表示で新しい表示を上書きしてはいけない。
 * 捨てた表示に付いていた行 (`last`) も出さない (下の帯は、いちばん新しい操作を出す)。
 *
 * 別の文書に替わったら (新規・開く)、開いていたクリップは閉じる。ID は文書ごとに数え直されるので、
 * 前の文書の ID を、替わった先の文書に当てない。
 */
function show(state: SessionState, view: View, last: LastRun): SessionState {
  if (!isNewer(view, state.view)) return state;
  const sameDocument = state.view?.document === view.document;
  return { ...state, view, last, selected: sameDocument ? state.selected : null };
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
      return show(state, event.view, state.last);
    case "ran": {
      // 答えが返った。もう待っていない。
      const answered = { ...hearing(state, event.view.audio), waiting: null };
      const shown = show(answered, event.view, withDropped({ line: event.line }, event.dropped));
      // もっと新しい表示が出ていて、この答えを描かなくても、送らなかった操作があったことは知らせる。
      return shown === answered ? { ...answered, last: withDropped(state.last, event.dropped) } : shown;
    }
    case "failed":
      // 断りには通し番号が無い。遅れて届いても、その依頼の行と一緒に出す (表示は変えない)。
      return {
        ...state,
        waiting: null,
        last: withDropped(
          {
            line: event.line,
            error: event.error,
            ...(event.conflict === undefined ? {} : { conflict: event.conflict }),
          },
          event.dropped,
        ),
      };
    case "waiting":
      return { ...state, waiting: requestToCli(event.request) };
    case "external":
      return show(state, event.view, { line: requestToCli(event.request), external: true });
    case "selected":
      return { ...state, selected: event.at };
    case "shortcuts":
      return { ...state, shortcuts: event.open };
    case "closing":
      return { ...state, closing: event.state };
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
    const conflict = conflictOf(request, outcome.refusal);
    const error = refusalText(outcome.refusal);
    return {
      event:
        conflict === null
          ? { kind: "failed", line, error, dropped }
          : { kind: "failed", line, error: `${error} — ${AGAIN}`, dropped, conflict },
      reload: reloadsAfter(outcome.refusal),
    };
  }
  // 読んだだけの表示は、最後の操作の行を変えない。
  const event: SessionEvent =
    request.op === "show" ? { kind: "loaded", view: outcome.view } : { kind: "ran", line, view: outcome.view, dropped };
  return { event, reload: false };
}

/** 競合として断られた保存の、断りの文に添える案内。 */
const AGAIN = "同じ場所へもう 1 度保存すると、いまディスクにあるこの版を置き換えます";

/** 依頼が、置き換えられる版つきの保存の競合として断られたなら、その保存先と版。 */
function conflictOf(request: Request, refusal: Refusal): SaveConflict | null {
  if (request.op !== "save" || request.path === null) return null;
  if (refusal.kind !== "conflict" || refusal.found === undefined) return null;
  return { path: request.path, found: refusal.found };
}

/**
 * 保存していない編集が書き留められていないときに、下の帯に出す文と、その理由。書き留められていれば null。
 * 理由 (アプリが言う文) は、そのまま出す。
 */
export function protectionNotice(protection: Protection): { text: string; reason: string } | null {
  switch (protection.state) {
    case "protected":
      return null;
    case "degraded":
      return { text: "未保存の編集を記録できていません", reason: protection.reason };
    case "off":
      return { text: "未保存の編集は記録されません", reason: protection.reason };
    default:
      return protection satisfies never;
  }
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
 * 「置き換えますか」と確かめていても、確かめたあとで別のファイルが作られているかもしれない)。置き換えるのは、
 * いま下の帯に出ている断り (`acknowledged`) と同じ場所へ、もう 1 度保存したときだけ。そのときは、断りにあった版の
 * 指紋を添える (アプリは、ファイルがいまもその版のときだけ置き換える)。
 */
export async function fileRequestFor(
  action: DocumentAction,
  current: View,
  prompts: FilePrompts,
  acknowledged: SaveConflict | null = null,
): Promise<FileRequest | null> {
  const expected = expecting(believedOf(current));
  if ((action === "new" || action === "open") && current.dirty && !(await prompts.confirmDiscard())) return null;
  if (action === "new") return { op: "new", ...expected };
  if (action === "open") {
    const path = await prompts.pickFileToOpen();
    return path === null ? null : { op: "open", path, ...expected };
  }
  const path = action === "save" && current.path !== null ? current.path : await prompts.pickFileToSave(current.path);
  if (path === null) return null;
  return acknowledged?.path === path
    ? { op: "save", path, overwrite: acknowledged.found, ...expected }
    : { op: "save", path, ...expected };
}
