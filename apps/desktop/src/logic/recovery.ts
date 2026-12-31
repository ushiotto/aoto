// 前の起動が残した、保存していない作業 (View.recovery) を、取り戻す・捨てる・あとにする手順。
// React にも Tauri にも時計にも依存しない (頼むことは引数で受け取る)。
//
// 何かを失う選択 (捨てる、いまの未保存の編集がある文書を替える、ファイルと合わない作業を取り戻す) は、どれも確かめてから送る。
import type { DocumentId, Recoverable, RecoveredWork, View } from "../types";
import type { DialogOperations } from "./closeDialog";
import type { After } from "./closeWait";
import type { Delivery } from "./outbox";
import { whyNot } from "./refusal";
import { stated, type Stated } from "./premiseFiles";
import { discardRequest, recoverRequest } from "./request";
import { unreadIn, type Mismatch } from "./recoveryUnread";
import { createSteps, readNow, UNREADABLE } from "./steps";
import { isNewer } from "./viewOrder";

/** 並んでいる作業と、記録の大きさの合計。 */
export interface Shelf {
  entries: readonly Recoverable[];
  bytes: number;
}

/** 確かめる段。 */
interface Unsaved {
  phase: "unsaved";
  entry: Recoverable;
  seen: View;
}

/**
 * 手順の、いまの段。
 *
 * - `list`: 一覧を出して、選んでもらっている。`error` は、直前に選んだことが通らなかった理由。
 * - `unsaved`: いまの文書に、保存していない編集がある。取り戻すと失われるので、確かめている。
 * - `mismatch`: 作業を始めたときのファイルの中身と、いまの中身が違う (`unread` があれば、その理由でファイルを見られない)。それでも取り戻すかを、確かめている。いまの編集も
 *   失うなら、ここでは送らず、`force` で確かめる (直前の確認と同じ場所の押し直しを、`force` への同意にしない)。
 * - `force`: いまの編集を失い、ファイルとも合わない作業を、それでも取り戻すかを、確かめている。
 * - `discard`: 作業を捨てるかを、確かめている。
 * - `working`: 選んだことを、実行している。
 * - `recovered`: 取り戻した文書を、いまも開いている。どこまで戻ったかを見せている。別の文書に替われば、閉じる。
 *
 * `seen` は、確かめたときに見ていた表示。送る依頼の前提にする: そのあとの編集は、確かめていないので、捨てずに断られる。
 */
export type RecoveryState =
  | { phase: "idle" }
  | { phase: "list"; shelf: Shelf; error: string | null }
  | Unsaved
  | Mismatch
  | (Omit<Mismatch, "phase"> & { phase: "force" })
  | { phase: "discard"; entry: Recoverable }
  | { phase: "working"; doing: "reading" | "recovering" | "discarding" }
  | { phase: "recovered"; at: Pick<View, "path" | "dirty" | "project">; work: RecoveredWork };

export const NOT_RECOVERING: RecoveryState = { phase: "idle" };

/** 一覧の 1 行ごとに選ぶこと。 */
export type EntryChoice = "recover" | "discard";
/** ダイアログの下のボタンで選ぶこと。`later` は、何もせずに残す。`back` は、一覧へ戻る。 */
export type RecoveryChoice =
  "later" | "back" | "recover_anyway" | "recover_mismatch" | "recover_force" | "discard_confirmed" | "done";

/** どのボタンが、キーの登録簿のどの操作か。 */
export const RECOVERY_OPERATIONS: DialogOperations<EntryChoice | RecoveryChoice> = {
  recover: "recovery_recover",
  discard: "recovery_discard",
  later: "cancel",
  back: "cancel",
  recover_anyway: "recovery_recover",
  recover_mismatch: "recovery_recover",
  recover_force: "recovery_recover",
  discard_confirmed: "recovery_discard",
  done: "cancel",
};

/** 手順が、外に頼むこと。 */
export interface RecoveryDeps {
  after: After;
  /** アプリのいまの状態を読む。読めなければ null。 */
  read: () => Promise<View | null>;
  /** 依頼を、ほかの操作と同じ列で送り、結果を下の帯に出す。前提は、`seen` だけ。 */
  send: (seen: View, request: Stated | null) => Promise<Delivery>;
  /** いまの段を画面に出す。 */
  show: (state: RecoveryState) => void;
}

export interface Recoveries {
  /** 新しい表示が描かれた。起動したときと、作業の残っているファイルを開いたときは、一覧を出す。 */
  see: (view: View) => void;
  /** 一覧を出す (下の帯のしるしを押した)。残っていなければ、何もしない。 */
  open: () => void;
  /** 一覧の 1 行のボタンを押した。 */
  pick: (choice: EntryChoice, journal: DocumentId) => void;
  /** 下のボタンで選んだ。いまの段で選べないものは、何もしない。 */
  choose: (choice: RecoveryChoice) => void;
  /** 何もせずに閉じる (窓を閉じる手順が始まった)。作業は残る。 */
  dismiss: () => void;
}

/** いま開いているファイルの作業か。 */
const own = (entry: Recoverable): boolean => entry.current && entry.path !== null;

/** 並んでいる作業。いま開いているファイルのものを先に、新しい順に。 */
export function shelfOf(view: View): Shelf {
  const all = view.recovery ?? [];
  const entries = all.toSorted(
    (a, b) => Number(own(b)) - Number(own(a)) || (b.modified_ms ?? 0) - (a.modified_ms ?? 0),
  );
  const bytes = view.recovery_bytes ?? entries.reduce((total, entry) => total + entry.bytes, 0);
  return { entries, bytes };
}

/**
 * `view` が描かれたとき、尋ねられなくても一覧を出すか: 起動したとき (`before` が無い) に作業が残っている、
 * 作業の残っているファイルを開いた。ほかのファイルの作業しか残っていなければ、開いただけでは出さない。
 */
export function offers(before: View | null, view: View): boolean {
  const { entries } = shelfOf(view);
  if (before === null) return entries.length > 0;
  return before.document !== view.document && view.path !== null && entries.some((entry) => entry.current);
}

/** 確かめている相手 (作業と、替えられる文書) が、`view` にまだあるか。 */
const stillThere = (asking: { entry: Recoverable; seen?: View }, view: View): boolean =>
  (asking.seen === undefined || asking.seen.document === view.document) &&
  shelfOf(view).entries.some((candidate) => candidate.journal === asking.entry.journal);

/** `view` の文書が、記録 `journal` から取り戻したものなら、その結果を見せる段。違えば null。 */
function resultIn(view: View, journal: DocumentId): RecoveryState | null {
  const { path, dirty, project, recovered } = view;
  return recovered?.journal === journal ? { phase: "recovered", at: { path, dirty, project }, work: recovered } : null;
}

/** `choice` が、何も頼まずに段を替えるだけのもの (閉じる、合わないことを読んで先へ進む) なら、その段。違えば null。 */
function turned(state: RecoveryState, choice: RecoveryChoice): RecoveryState | null {
  if (choice === "later" && state.phase === "list") return NOT_RECOVERING;
  if (choice === "done" && state.phase === "recovered") return NOT_RECOVERING;
  return choice === "recover_mismatch" && state.phase === "mismatch" ? { ...state, phase: "force" } : null;
}

/** `choice` が、いまの段で、確かめたうえで取り戻すことなら、その相手。いまの段で選べないものなら null。 */
function agreedTo(state: RecoveryState, choice: RecoveryChoice): { entry: Recoverable; seen: View } | null {
  if (choice === "recover_anyway") return state.phase === "unsaved" ? state : null;
  if (choice !== "recover_force") return null;
  if (state.phase === "force") return state;
  return state.phase === "mismatch" && !state.seen.dirty ? state : null;
}

const GONE = "その作業は、もう残っていません";
const REPLACED = "確かめているあいだに、別の文書に替わりました";

/** 一覧の段。`view` に残っている作業が無ければ、閉じる。 */
function listOf(view: View | null, error: string | null): RecoveryState {
  const shelf = view === null ? null : shelfOf(view);
  return shelf === null || shelf.entries.length === 0 ? NOT_RECOVERING : { phase: "list", shelf, error };
}

/** 確かめる段。答えを待つあいだに、相手 (作業と、替えられる文書) が `now` から無くなっていたら、尋ねずに一覧へ戻る。 */
function questionOn(asking: Unsaved | Mismatch, now: View): RecoveryState {
  if (stillThere(asking, now)) return asking;
  return listOf(now, now.document === asking.seen.document ? GONE : REPLACED);
}

export function createRecoveries(deps: RecoveryDeps): Recoveries {
  let state: RecoveryState = NOT_RECOVERING;
  /** 最後に描かれた表示。 */
  let latest: View | null = null;
  const steps = createSteps();

  const set = (next: RecoveryState) => {
    state = next;
    deps.show(next);
  };
  /** `now` (手もとに届いた表示) と、最後に描かれた表示の、新しいほう。 */
  const newest = (now: View): View => (latest === null || isNewer(now, latest) ? now : latest);
  /** 一覧へ戻る。`now` は、いま手もとにある表示 (まだ描かれていないことがある)。残っていなければ、閉じる。 */
  const list = (error: string | null, now: View | null = null) => {
    set(listOf(now === null ? latest : newest(now), error));
  };

  const ask = (asking: Unsaved | Mismatch) => {
    set(questionOn(asking, newest(asking.seen)));
  };

  /** 段を 1 つ進める。途中で投げられたら (アプリに届かない、など)、一覧へ戻って理由を出す。 */
  const start = (
    doing: Extract<RecoveryState, { phase: "working" }>["doing"],
    step: (alive: () => boolean) => Promise<void>,
  ) => {
    set({ phase: "working", doing });
    steps.start(step, list);
  };

  /** いまの状態を読み、作業 `journal` がまだ並んでいれば返す。なければ、一覧へ戻って null。 */
  const reread = async (journal: DocumentId, alive: () => boolean) => {
    const seen = await readNow(deps);
    if (!alive()) return null;
    if (seen === null) {
      list(UNREADABLE);
      return null;
    }
    const entry = shelfOf(seen).entries.find((candidate) => candidate.journal === journal);
    if (entry !== undefined) return { entry, seen };
    list(GONE, seen);
    return null;
  };

  const recover = async (entry: Recoverable, seen: View, force: boolean, alive: () => boolean) => {
    const delivery = await deps.send(seen, stated(recoverRequest(seen, entry.journal, force), seen, seen));
    if (!alive()) return;
    if (delivery.sent && delivery.outcome.ok) {
      // 答えを待つあいだに、別の文書に替わっていることがある。いまの文書が、選んだ作業を取り戻したものかを見る。
      const now = newest(delivery.outcome.view);
      set(resultIn(now, entry.journal) ?? listOf(now, "取り戻しましたが、いまは別の文書を開いています"));
      return;
    }
    const unread = force ? undefined : unreadIn(delivery);
    if (unread === undefined) list(whyNot(delivery));
    else ask({ phase: "mismatch", entry, seen, unread });
  };

  const discard = async (journal: DocumentId, alive: () => boolean) => {
    const found = await reread(journal, alive);
    if (found === null) return;
    const delivery = await deps.send(found.seen, stated(discardRequest(found.seen, journal), found.seen, found.seen));
    if (!alive()) return;
    if (delivery.sent && delivery.outcome.ok) list(null, delivery.outcome.view);
    else list(whyNot(delivery));
  };

  return {
    see(view) {
      if (latest !== null && !isNewer(view, latest)) return;
      const before = latest;
      latest = view;
      if (state.phase === "idle") {
        if (offers(before, view)) list(null);
      } else if (state.phase === "list") list(state.error);
      else if (state.phase === "recovered") set(resultIn(view, state.work.journal) ?? NOT_RECOVERING);
      else if ("entry" in state && !stillThere(state, view)) list(null);
    },
    open() {
      if (state.phase === "idle") list(null);
    },
    pick(choice, journal) {
      if (state.phase !== "list") return;
      const entry = state.shelf.entries.find((candidate) => candidate.journal === journal);
      if (entry === undefined) return;
      if (choice === "discard") set({ phase: "discard", entry });
      else if (entry.problem === undefined)
        start("reading", async (alive) => {
          const found = await reread(journal, alive);
          if (found === null) return;
          if (found.seen.dirty) ask({ phase: "unsaved", ...found });
          else await recover(found.entry, found.seen, false, alive);
        });
    },
    choose(choice) {
      const next = turned(state, choice);
      if (next !== null) set(next);
      else if (choice === "back" && "entry" in state) list(null);
      else if (choice === "discard_confirmed" && state.phase === "discard") {
        const { journal } = state.entry;
        start("discarding", (alive) => discard(journal, alive));
      } else {
        const agreed = agreedTo(state, choice);
        if (agreed !== null)
          start("recovering", (alive) => recover(agreed.entry, agreed.seen, choice === "recover_force", alive));
      }
    },
    dismiss() {
      steps.cancel();
      if (state.phase !== "idle") set(NOT_RECOVERING);
    },
  };
}
