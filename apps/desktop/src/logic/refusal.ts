// アプリが依頼を断ったときに、画面がすること。種類 (`Refusal.kind`) だけで決め、文面は読まない。
import type { FailureKind, Refusal, View } from "../types";

/** 依頼の結果。通れば、そのあとの表示。断られたら、その種類と文。 */
export type Outcome = { ok: true; view: View } | { ok: false; refusal: Refusal };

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
 * アプリ本体の `execute` が返すのは `rejected`・`stale`・`conflict`・`locked` だけ。ほかは、アプリと CLI のあいだの通信 (`aoto-ipc`) の種類で、
 * 画面が同じ通信を使うようになったときの反応を、ここで先に決めてある。
 */
const HANDLING: Readonly<Record<FailureKind, Handling>> = {
  rejected: { reload: false },
  bad_request: { reload: false },
  line_too_long: { reload: false },
  timeout: { reload: false },
  busy: { reload: false },
  stale: { reload: true, notice: "画面の外で変更されていたので、実行せずに読み直しました" },
  // ファイルが、開いたあとで書き換えられていた。アプリの中の状態は正しいので、読み直さない (選ばせるダイアログは #87)。
  conflict: { reload: false, notice: "ディスクのファイルが変わっていたので、上書きしませんでした" },
  locked: { reload: false, notice: "ほかの aoto がファイルを書き換えている最中でした。もう 1 度実行してください" },
  already_done: { reload: true, notice: "もう実行してあります。もう 1 度は実行せずに読み直しました" },
  outcome_unknown: { reload: true, notice: "実行されたか分かりません。もう 1 度は実行せずに読み直しました" },
  protocol_mismatch: { reload: false, notice: "アプリと版が合いません。aoto を更新してください" },
};

/** 断られたあと、アプリのいまの状態を読み直すか。 */
export const reloadsAfter = (refusal: Refusal): boolean => HANDLING[refusal.kind].reload;

/** 画面の下の帯に出す文。 */
export function refusalText(refusal: Refusal): string {
  const { notice } = HANDLING[refusal.kind];
  return notice === undefined ? refusal.message : `${notice}: ${refusal.message}`;
}

const isKind = (value: unknown): value is FailureKind => typeof value === "string" && Object.hasOwn(HANDLING, value);

/**
 * Tauri の呼び出しが失敗として返した値を、断りとして読む。アプリの `execute` は `{ kind, message }` を返す。
 * それ以外 (依頼がアプリに読めなかったときに Tauri が返す文字列など) は、読めない依頼 (`bad_request`) として扱う。
 */
export function asRefusal(error: unknown): Refusal {
  if (typeof error === "object" && error !== null && "kind" in error && "message" in error) {
    const { kind, message } = error;
    if (isKind(kind) && typeof message === "string") return { kind, message };
  }
  return { kind: "bad_request", message: error instanceof Error ? error.message : String(error) };
}
