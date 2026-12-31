// アプリが依頼を断ったときに、画面がすること。種類 (`Refusal.kind`) だけで決め、文面は読まない。
import type { AppReason, CommandError, FailureKind, FileIdentity, Refusal, SentView, View } from "../types";
import type { Delivery, Unmade } from "./outbox";
import type { Refused } from "./refusals/command";

/** アプリのいまの状態を読むのを待つ、いちばん長い時間 (ミリ秒)。 */
export const READ_WAIT_MS = 5000;

/** 依頼の結果。通れば、そのあとの表示。断られたら、その種類と文。理由の、画面の文は、届いたところ (src/logic/arrival.ts) で付く。 */
export type Outcome = { ok: true; view: View } | { ok: false; refusal: Refused };
/** アプリから届いたままの {@link Outcome}: 変わっていない曲の並びが、まだ入っていない (src/logic/heldSongs.ts)。 */
export type SentOutcome = { ok: true; view: SentView } | Extract<Outcome, { ok: false }>;

interface Handling {
  /** アプリのいまの状態を読み直すか。読み直すだけで、依頼は送り直さない。 */
  reload: boolean;
  /** 利用者に伝える前置き。無ければ、アプリの文だけを出す。 */
  notice?: string;
}

/**
 * 断りの種類ごとの反応。Rust の `aoto_ipc::FailureKind` に種類が増えると、ここで選ぶまで型が通らない。
 *
 * どの種類でも、依頼を自動では送り直さない (見ていた状態が違っていたのだから、同じ操作が同じ意味とは限らない)。
 * アプリ本体の `execute` が返すのは `rejected`・`stale`・`unsaved`・`quitting`・`conflict`・`locked`・`not_durable`・`audio` と、仕事の `job_running`・`cancelled`・`no_such_job`、見つけた音の `replaced`・`not_answering` と `sound_` で始まるもの、録音の `not_armed` から `no_such_take` まで。ほかは、アプリと CLI のあいだの通信 (`aoto-ipc`) の種類で、
 * 画面が同じ通信を使うようになったときの反応を、ここで先に決めてある。
 */
const HANDLING: Readonly<Record<FailureKind, Handling>> = {
  // 理由がデータで付かないのは、運が悪いときだけのもの (何も付けない種類は aoto-app/src/reasons.rs が選ぶ)。
  rejected: { reload: false },
  bad_request: { reload: false },
  line_too_long: { reload: false },
  timeout: { reload: false },
  busy: { reload: false },
  stale: { reload: true, notice: "画面の外で変更されていたので、実行せずに読み直しました" },
  // 終えようとしたが、保存していない変更があった (見ていたあとに、CLI が編集した)。読み直して、保存するか捨てるかを尋ねる
  // (src/logic/close.ts)。
  unsaved: { reload: true, notice: "保存していない変更があるので、閉じませんでした" },
  // 終える依頼がもう通っていて、アプリは終わるところ (終えられなければ、また依頼を受ける)。
  quitting: { reload: false, notice: "アプリを終えるところなので、実行していません" },
  // ファイルが、知っている中身と違った (保存の競合、ファイルと合わない前の起動の作業)。アプリの中の状態は正しいので、
  // 読み直さない。どうするかは、ダイアログで選んでもらう (src/logic/conflict.ts、src/logic/recovery.ts)。
  conflict: { reload: false, notice: "ディスクのファイルが、知っている中身と違うので、実行しませんでした" },
  locked: { reload: false, notice: "ほかの aoto がファイルを書き換えている最中でした。もう 1 度実行してください" },
  already_done: { reload: true, notice: "もう実行してあります。もう 1 度は実行せずに読み直しました" },
  outcome_unknown: { reload: true, notice: "実行されたか分かりません。もう 1 度は実行せずに読み直しました" },
  not_durable: {
    reload: true,
    notice:
      "実行されましたが、ディスクへの書き出しか片づけが、最後まで済んだと確かめられませんでした。保存なら、もう 1 度保存してください",
  },
  audio: { reload: false },
  // 仕事 (src/logic/jobs.ts)。どれも、何も変わっていない。
  job_running: { reload: false, notice: "別の仕事が進んでいるので、実行していません" },
  cancelled: { reload: false, notice: "やめました。何も変わっていません" },
  replaced: { reload: false, notice: "あとから頼んだものに替わりました" },
  not_answering: { reload: false, notice: "ディスクが答えないので、音を読めません" },
  sound_gone: { reload: false, notice: "音のファイルがありません。調べ直してください" },
  sound_changed: { reload: false, notice: "音の中身が変わっています。調べ直してください" },
  sound_not_downloaded: { reload: false, notice: "手元にない音です。Finder で取ってきてください" },
  // 取り込みながら切り分ける音。どちらも、何も取り込んでいない。
  nothing_to_slice: {
    reload: false,
    notice:
      "打音が 1 つだけか、見つからない音なので、切り分けません。1 つの音としてなら、ドラムのパッドやサンプラーに入れられます",
  },
  too_many_slices: {
    reload: false,
    notice:
      "切り分けると、パッドの上限 (64 枚) を超えます。新しいトラックに置き、使うところを決めてから、スライスで切ってください",
  },
  no_such_job: { reload: false, notice: "その仕事は、もう終わっています" },
  // 録音。どれも、何も変わっていない。
  not_armed: { reload: false, notice: "録音の対象にしていないトラックには録れません" },
  already_recording: { reload: false, notice: "もう録音しています。先に終えてください" },
  not_recording: { reload: false, notice: "録音していません" },
  take_in_use: { reload: false, notice: "そのテイクは、録音しているか、プロジェクトに入れている途中です" },
  no_such_take: { reload: false, notice: "そのテイクはありません" },
  protocol_mismatch: { reload: false, notice: "アプリと版が合いません。aoto を更新してください" },
};

/** 断られたあと、アプリのいまの状態を読み直すか。 */
export const reloadsAfter = (refusal: Refusal): boolean => HANDLING[refusal.kind].reload;

/** 操作したクリップの、いまの中身を読めなかった。 */
export const UNREAD = "クリップの中身を読めなかったので、いまの操作は送っていません";

/** 押したときに見ていたものが、送る直前には無かった。 */
export const GONE = "操作したものが、もう無いか、することが無くなったので、いまの操作は送っていません";
export function notMade(why: Unmade): string {
  if (typeof why === "object") return why.refused;
  return why === "unread" ? UNREAD : GONE;
}

/** 画面の下の帯に出す文。理由がデータで付いていれば、画面の文 (src/logic/refusals/)。 */
export function refusalText(refusal: Refused): string {
  if (refusal.said !== undefined) return refusal.said;
  const { notice } = HANDLING[refusal.kind];
  return notice === undefined ? refusal.message : `${notice}: ${refusal.message}`;
}

/** {@link refusalText} に、CLI が出すのと同じ英語の文も入れた、すべて。ポインターを重ねると出る。 */
export function refusalTitle(refusal: Refused): string {
  const text = refusalText(refusal);
  return refusal.said === undefined ? text : `${text}\n${refusal.message}`;
}

/** 理由がデータで付いていない `rejected` の、短い言い方。 */
const FAILED = "実行できませんでした";

/** 断られたことの、短い言い方 (種類だけでは言えなければ null) と、アプリの文も入れた、すべて。 */
export function briefly(refusal: Refused): { short: string | null; full: string } {
  const unnamed = refusal.kind === "rejected" ? FAILED : null;
  return { short: refusal.said ?? HANDLING[refusal.kind].notice ?? unnamed, full: refusalTitle(refusal) };
}

/** 依頼が通らなかった理由 (ダイアログに出す)。 */
export function whyNot(delivery: Delivery): string {
  if (!delivery.sent && delivery.why !== undefined) return notMade(delivery.why);
  if (!delivery.sent) return "前の操作が通らなかったので、送っていません";
  return delivery.outcome.ok ? "" : refusalText(delivery.outcome.refusal);
}

/** 録音を始められなかったときに、することの言葉。始まったあとに入力が使えなかったときは、結果が言う (src/logic/recordingText.ts)。 */
const TO_START: Readonly<Partial<Record<FailureKind, string>>> = {
  not_armed: "「録音の対象にする」(R) を押してから、もう 1 度録音してください",
  audio: "音声の出力が動いているかと、音声の設定の Input で選んだ入力を確かめて、もう 1 度録音してください",
};

/** 録音を始める依頼が通らなかった理由と、すること。 */
export function whyNotStarted(delivery: Delivery): string {
  const why = whyNot(delivery);
  if (!delivery.sent || delivery.outcome.ok) return why;
  const next = TO_START[delivery.outcome.refusal.kind];
  return next === undefined ? why : `${why}。${next}`;
}

const isKind = (value: unknown): value is FailureKind => typeof value === "string" && Object.hasOwn(HANDLING, value);

/** 保存の競合に付いてくる、そのときディスクにあった版の指紋。その形でなければ、無いものとして扱う。 */
function asIdentity(value: unknown): FileIdentity | undefined {
  if (typeof value !== "object" || value === null || !("bytes" in value) || !("sha256" in value)) return undefined;
  const { bytes, sha256 } = value;
  return typeof bytes === "number" && typeof sha256 === "string" ? { bytes, sha256 } : undefined;
}

const isNamed = (value: unknown): boolean =>
  typeof value === "object" && value !== null && "name" in value && typeof value.name === "string";
/** 断られた理由。画面はアプリと一緒に作られるので、名前があれば、その形とみなす。 */
const isReason = (value: unknown): value is CommandError => isNamed(value);
const isAppReason = (value: unknown): value is AppReason => isNamed(value);

/**
 * Tauri の呼び出しが失敗として返した値を、断りとして読む。アプリの `execute` は `{ kind, message }` を返す (コマンドが断られたときは、その理由 `why` も、アプリ自身の断りなら `app` も)。
 * それ以外 (依頼がアプリに読めなかったときに Tauri が返す文字列など) は、読めない依頼 (`bad_request`) として扱う。
 */
export function asRefusal(error: unknown): Refusal {
  if (typeof error === "object" && error !== null && "kind" in error && "message" in error) {
    const { kind, message } = error;
    if (isKind(kind) && typeof message === "string") {
      const found = "found" in error ? asIdentity(error.found) : undefined;
      const why = "why" in error && isReason(error.why) ? error.why : undefined;
      const app = "app" in error && isAppReason(error.app) ? error.app : undefined;
      return { kind, message, ...(found && { found }), ...(why && { why }), ...(app && { app }) };
    }
  }
  return { kind: "bad_request", message: error instanceof Error ? error.message : String(error) };
}
