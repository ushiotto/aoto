// 画面からの依頼を、1 つずつ順に送る列。React にも Tauri にも依存しない (送り方は引数で受け取る)。
import type { Request } from "../types";
import { reloadsAfter, type Outcome } from "./refusal";
import { believedOf, type Believed } from "./request";

/** 依頼 1 つの行く末。送らなかったときは、アプリには何も届いていない。 */
export type Delivery = { sent: true; request: Request; outcome: Outcome } | { sent: false };

export interface Outbox {
  /**
   * 依頼を 1 つ、前の依頼の答えが返ってから送る。
   *
   * - `seen` は、操作したときに画面に出ていた文書と revision。
   * - `build` は、前提を受け取って依頼を作る。
   * - `follows` は、答えを待っている自分の依頼の続きとして送ってよいか。編集は続きにする。
   *   新規・開く・保存は、確かめたときに見ていたものだけを前提にするので、続きにしない。
   */
  send: (seen: Believed, build: (believed: Believed) => Request, follows?: boolean) => Promise<Delivery>;
}

/**
 * 前提 (文書と revision) は、こう決める。
 *
 * - 答えを待っている依頼が無いときに出した操作は、見ていたもの (`seen`) を前提にする。
 * - 自分の依頼の答えを待っているあいだに出した操作は、その答えの文書と revision を前提にする
 *   (画面はまだ前の revision を描いているが、進めたのは自分。外からの変更が挟まっていれば、アプリが `stale` で断る)。
 *   前の依頼が通らなかったら、何も変わっていないので、同じ前提のまま送る。
 * - 前の依頼が `stale` などで読み直しになったら、続きは送らない (見ていた状態が違っていた)。
 *   前の依頼で文書が替わったときも、前の文書を見て出した続きは送らない。
 */
export function createOutbox(execute: (request: Request) => Promise<Outcome>): Outbox {
  let tail: Promise<unknown> = Promise.resolve();
  let waiting = 0;
  /** 最後に送った自分の依頼のあとの、文書と revision。読み直しになったら null。 */
  let lineage: Believed | null = null;

  const deliver = async (
    believed: Believed | null,
    seen: Believed,
    build: (believed: Believed) => Request,
  ): Promise<Delivery> => {
    if (believed === null || believed.document !== seen.document) return { sent: false };
    const request = build(believed);
    const outcome = await execute(request);
    if (outcome.ok) lineage = believedOf(outcome.view);
    else lineage = reloadsAfter(outcome.refusal) ? null : believed;
    return { sent: true, request, outcome };
  };

  return {
    send(seen, build, follows = true) {
      const continues = follows && waiting > 0;
      waiting += 1;
      const delivery = tail
        .then(() => deliver(continues ? lineage : seen, seen, build))
        .finally(() => {
          waiting -= 1;
        });
      tail = delivery.catch(() => null);
      return delivery;
    },
  };
}
