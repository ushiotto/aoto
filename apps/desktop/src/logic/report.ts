// 送った依頼の結果を、画面の状態に伝える出来事と、下の帯の文にする。React にも Tauri にも依存しない。
import { requestToCli } from "./cli";
import type { Delivery } from "./outbox";
import { briefly, notMade, reloadsAfter } from "./refusal";
import type { SessionEvent, SessionState } from "./session";

export type { Delivery, SessionState };

/**
 * 送った依頼の結果を、画面に起こすことにする: 状態に伝える出来事と、アプリのいまの状態を読み直すかどうか。
 * 送らなかった依頼 (前の依頼が読み直しになった、文書が替わった) は、何も起こさない: 送らなかったことは、
 * そうさせた依頼の結果 (`dropped`) が知らせる。依頼を作れなかったものは、ほかに知らせるものがないので、ここで言う。
 *
 * 断られたら、その依頼の行と一緒に理由を出す。前提が違っていた (`stale`) などで読み直すときも、依頼は送り直さない
 * (src/logic/refusal.ts)。
 *
 * `quiet` は、画面がひとりでに読んだもの: 通っても断られても、下の帯は、利用者の操作のまま。その `stale` は、文書のことではないので、
 * 読み直さない。やめた検索も、同じ: 打ち直すたびに、前の言葉の検索をやめる (src/logic/soundSearch.ts)。
 */
export function reportOf(delivery: Delivery, quiet = false): { event: SessionEvent; reload: boolean } | null {
  if (!delivery.sent) {
    const { why } = delivery;
    if (why === undefined) return null;
    return {
      event: { kind: "failed", line: "aoto --live", error: notMade(why), dropped: 0 },
      reload: why === "unread",
    };
  }
  const { request, outcome, dropped } = delivery;
  const stopped = request.op === "sound_search" && !outcome.ok && outcome.refusal.kind === "cancelled";
  const line = quiet || stopped ? null : requestToCli(request);
  if (!outcome.ok) {
    // 帯には、種類で言える文だけ。アプリの英語の文は、ポインターを重ねると出る。
    const { short, full } = briefly(outcome.refusal);
    const error = short ?? full;
    // 止めたのも、選び直したのも、本人。失敗ではないので、そう見せない。
    const calm = ["silenced", "setting_overtaken"].includes(outcome.refusal.app?.name ?? "");
    return {
      event: { kind: "failed", line, error, ...(full === error ? {} : { full }), ...(calm && { calm }), dropped },
      reload: reloadsAfter(outcome.refusal) && !(quiet && outcome.refusal.kind === "stale"),
    };
  }
  // 読んだだけの表示は、最後の操作の行を変えない。
  const event: SessionEvent =
    request.op === "show"
      ? { kind: "loaded", view: outcome.view }
      : { kind: "ran", line, request, view: outcome.view, dropped };
  return { event, reload: false };
}

/** 下の帯に出す行: 答えを待っている依頼があればその行、なければ最後の操作の行。 */
export function statusLine(state: Pick<SessionState, "last" | "waiting">): string {
  return state.waiting ?? state.last.line;
}

type Status = Pick<SessionState, "last" | "waiting">;

function resultText({ last, waiting }: Status, error: string | undefined): string {
  if (waiting !== null) return "応答待ち…";
  const result = error ?? (last.external === true ? "ok · CLI から" : "ok");
  return last.dropped === undefined ? result : `${result} · 待っていた操作 ${last.dropped} 件は送っていません`;
}

/** 画面下部の右端に出す結果。 */
export const statusText = (status: Status): string => resultText(status, status.last.error);

/** 失敗を言っていないか。 */
export const isCalm = ({ last, waiting }: Status): boolean =>
  last.error === undefined || last.calm === true || waiting !== null;

/** ポインターを重ねると出る結果。断られた理由の、英語の文も言う。 */
export const statusTitle = (status: Status): string => resultText(status, status.last.full ?? status.last.error);
