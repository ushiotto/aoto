// 窓を閉じる手順 (src/logic/close.ts) の、待つところ: 期限つきで待つ、終わった操作の行く末を数え続ける、長びく保存を待つ。
import type { View } from "../types";
import type { Delivery, Tally } from "./outbox";

/** 閉じる手順 1 回 (窓を閉じようとしてから、閉じるか、やめるまで)。何度待っても、同じもの。 */
export interface Operation {
  /** 待ちはじめてから終わった操作の、行く末の数の合計。 */
  total: Tally;
  /** 列が空になるのを待っているもの。時間が切れても捨てない (捨てると、そのあとの失敗を数え落とす)。 */
  idle: Promise<void> | null;
}

export const newOperation = (): Operation => ({
  total: { done: 0, refused: 0, unknown: 0, unsent: 0 },
  idle: null,
});

/** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
export type After = (ms: number, run: () => void) => () => void;

/** `ms` ミリ秒までに `promise` が片づけば、その値。片づかなければ null。 */
export const within = <T>(after: After, ms: number, promise: Promise<T>): Promise<{ value: T } | null> =>
  new Promise((resolve, reject) => {
    const cancel = after(ms, () => {
      resolve(null);
    });
    const wait = async () => {
      try {
        resolve({ value: await promise });
      } catch (error) {
        reject(error instanceof Error ? error : new Error(String(error)));
      } finally {
        cancel();
      }
    };
    void wait();
  });

/** 列が空になるのを待ち、行く末を合計に足す。前の待ちが続いていれば、それを待つ。 */
export function drained(deps: { idle: () => Promise<Tally> }, operation: Operation): Promise<void> {
  const watch = async () => {
    const tally = await deps.idle();
    const { total } = operation;
    operation.total = {
      done: total.done + tally.done,
      refused: total.refused + tally.refused,
      unknown: total.unknown + tally.unknown,
      unsent: total.unsent + tally.unsent,
    };
    operation.idle = null;
  };
  operation.idle ??= watch();
  return operation.idle;
}

/** 保存の答えを待つうち、これだけたったら、閉じるのをやめられるようにする (ミリ秒)。答えないディスクでは、いつまでも返らない。 */
export const LATE_SAVE_MS = 3000;

/** 前の保存が書いているあいだ、済んだかを見るまでの間隔 (ミリ秒)。 */
export const LOOK_AGAIN_MS = 500;

/** 前の保存がまだ書いているので、断られたか。 */
export const isStillWriting = (delivery: Delivery): boolean =>
  delivery.sent && !delivery.outcome.ok && delivery.outcome.refusal.app?.name === "save_running";

interface Reading {
  after: After;
  read: () => Promise<View | null>;
}

/** 前の保存が済むのを待って、いまの状態を読む。読めないか、`view` と別の文書に替わったか、`alive` でなくなったら null。 */
export async function written(deps: Reading, alive: () => boolean, view: View): Promise<View | null> {
  await new Promise<void>((resolve) => {
    deps.after(LOOK_AGAIN_MS, resolve);
  });
  const now = alive() ? await deps.read() : null;
  if (!alive() || now?.document !== view.document) return null;
  return now.saving === undefined ? now : written(deps, alive, view);
}

/** `waited` を待つ。{@link LATE_SAVE_MS} までに済まなければ、`late` を呼んで、待ちつづける。 */
export async function lately<T>(after: After, waited: Promise<T>, late: () => void): Promise<T> {
  const stop = after(LATE_SAVE_MS, late);
  try {
    return await waited;
  } finally {
    stop();
  }
}
