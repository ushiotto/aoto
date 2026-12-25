// 窓を閉じる手順 (src/logic/close.ts) の、待つところ: 期限つきで待つ、終わった操作の行く末を数え続ける。
import type { Tally } from "./outbox";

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
