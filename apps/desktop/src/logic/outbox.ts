// 画面からの依頼を、1 つずつ順に送る列。React にも Tauri にも時計にも依存しない (送り方と待ち方は引数で受け取る)。
import type { Request, View } from "../types";
import { reloadsAfter, type Outcome } from "./refusal";
import { isNewer } from "./viewOrder";

/** 答えを待ちはじめてから、下の帯に「応答待ち」と出すまで (ミリ秒)。 */
export const WAITING_NOTICE_MS = 400;
/** 答えを待つのをやめるまで (ミリ秒)。やめた依頼は、実行されたか分からないものとして扱う。 */
export const ANSWER_TIMEOUT_MS = 10_000;

/**
 * 依頼 1 つの行く末。送らなかったときは、アプリには何も届いていない。
 * `dropped` は、この依頼の答えのせいで送らないことになった、うしろで待っていた依頼の数。
 */
export type Delivery = { sent: true; request: Request; outcome: Outcome; dropped: number } | { sent: false };

/** 列が外に頼むこと。 */
export interface Courier {
  /** 依頼をアプリに送る。 */
  execute: (request: Request) => Promise<Outcome>;
  /** `ms` ミリ秒たったら `run` を呼ぶ。戻り値を呼ぶと、やめる。 */
  after: (ms: number, run: () => void) => () => void;
  /** 送った依頼の答えが、{@link WAITING_NOTICE_MS} たっても返らない。 */
  waiting: (request: Request) => void;
}

export interface Outbox {
  /**
   * 依頼を 1 つ、前の依頼の答えが返ってから送る。
   *
   * - `seen` は、操作したときに画面に出ていた表示。
   * - `build` は、前提にする表示を受け取って依頼を作る (その表示の文書と revision を前提に添える)。送るものが無ければ null。
   * - `fresh` は、`seen` だけを前提にするか。新規・開く・保存は、確かめたときに見ていたものだけを前提にする。
   */
  send: (seen: View, build: (base: View) => Request | null, fresh?: boolean) => Promise<Delivery>;
  /**
   * 文書の外の依頼 (アプリの設定) を 1 つ、同じ列の順番で送る。前提 (文書と revision) を持たないので、どのつながりにも
   * 入らない: その答えが運んでくる表示は、だれも見て押していない。あとの依頼の前提にも、値の元にもしない。
   */
  aside: (request: Request) => Promise<Delivery>;
}

/** 続けて出した自分の依頼のつながり。`base` は、その最後の依頼が通ったあとの表示 (まだ無ければ、始めたときの表示)。 */
interface Chain {
  base: View;
}

/** 文書についての依頼。つながりに入り、答えが、つながりの次の前提になる。 */
interface Linked {
  seen: View;
  build: (base: View) => Request | null;
  chain: Chain;
}

/** 列で待つ依頼。`linked` が null なら、文書の外の依頼 ({@link Outbox.aside})。 */
interface Entry {
  linked: Linked | null;
  request: Request | null;
  settle: (delivery: Delivery) => void;
}

const unknown = (message: string): Outcome => ({ ok: false, refusal: { kind: "outcome_unknown", message } });

/**
 * 前提 (文書と revision) と、相対的な操作の元にする値は、こう決める。
 *
 * - 操作は、押したときに見ていた表示 (`seen`) から始まる「つながり」に入る。答えを待つあいだに続けて押した操作は、
 *   同じつながりの続き: 前の自分の依頼が通ったあとの表示を、前提にも、値の元にもする (＋ を 3 回押せば 3 つ進む)。
 *   前の依頼が通らなかったら、何も変わっていないので、同じ表示のまま続ける。
 * - 押したときの表示が、つながりの知っているどの表示よりも新しければ (CLI の変更が先に描かれた、読み直した)、
 *   そこから新しいつながりを始める: 見て押したものを、そのまま前提にする。あとから届いた表示の revision を、
 *   それより前に押した操作に付け替えることはしない。
 * - 前提が違って断られた (`stale`)・実行されたか分からないなど、読み直しになったら、そのとき待っていた依頼は、
 *   どれも送らない (見ていた状態が違っていた。新規・開く・保存も同じ)。数は、断られた依頼の {@link Delivery} に入る。
 *   自分の依頼で文書が替わったときも、前の文書を見て押した続きは送らず、数に入れる。
 * - 前提にするのは、描かれた表示と、自分の文書の依頼の答えだけ。文書の外の依頼 ({@link Outbox.aside}) の答えも
 *   表示を運んでくるが、それは見て押したものではないので、どのつながりの前提にもならない。
 * - 答えが返らない依頼で、うしろを止めたままにしない: {@link ANSWER_TIMEOUT_MS} で待つのをやめ、実行されたか
 *   分からないもの (`outcome_unknown`) として扱う。送り直さない。
 */
export function createOutbox(courier: Courier): Outbox {
  const queue: Entry[] = [];
  let running = false;
  let chain: Chain | null = null;

  /** 依頼を送って、答えを待つ。待ちすぎたら、待つのをやめる。 */
  const attempt = (request: Request): Promise<Outcome> =>
    new Promise((resolve) => {
      const timers: (() => void)[] = [];
      const finish = (outcome: Outcome) => {
        for (const cancel of timers.splice(0)) cancel();
        resolve(outcome);
      };
      timers.push(
        courier.after(WAITING_NOTICE_MS, () => {
          courier.waiting(request);
        }),
        courier.after(ANSWER_TIMEOUT_MS, () => {
          finish(unknown(`no answer within ${ANSWER_TIMEOUT_MS / 1000} s`));
        }),
      );
      courier.execute(request).then(finish, (error: unknown) => {
        finish(unknown(error instanceof Error ? error.message : String(error)));
      });
    });

  /** 待っている依頼を、送らないことにする。 */
  const drop = (entries: Entry[]): number => {
    for (const entry of entries) entry.settle({ sent: false });
    return entries.length;
  };

  /** 答えのあと、送らないことになった依頼を列から除く。その数を返す。 */
  const dropAfter = (own: Chain | null, outcome: Outcome): number => {
    if (!outcome.ok) return reloadsAfter(outcome.refusal) ? drop(queue.splice(0)) : 0;
    if (own === null) return 0;
    const replaced = ({ linked }: Entry) =>
      linked !== null && linked.chain === own && linked.seen.document !== outcome.view.document;
    const dropped = drop(queue.filter((entry) => replaced(entry)));
    queue.splice(0, queue.length, ...queue.filter((entry) => !replaced(entry)));
    return dropped;
  };

  const pump = async () => {
    if (running) return;
    running = true;
    for (let entry = queue.shift(); entry !== undefined; entry = queue.shift()) {
      const own = entry.linked?.chain ?? null;
      const request = entry.linked === null ? entry.request : entry.linked.build(entry.linked.chain.base);
      if (request === null) {
        entry.settle({ sent: false });
        continue;
      }
      // oxlint-disable-next-line no-await-in-loop -- 依頼は 1 つずつ順に送る。前の答えが、次の依頼の前提になる
      const outcome = await attempt(request);
      // つながりの前提を進めるのは、文書の依頼の答えだけ。
      if (outcome.ok && own !== null) own.base = outcome.view;
      entry.settle({ sent: true, request, outcome, dropped: dropAfter(own, outcome) });
    }
    running = false;
  };

  return {
    send(seen, build, fresh = false) {
      const continued = fresh || chain?.base.document !== seen.document || isNewer(seen, chain.base) ? null : chain;
      const own = continued ?? { base: seen };
      chain = own;
      return new Promise((resolve) => {
        queue.push({ linked: { seen, build, chain: own }, request: null, settle: resolve });
        void pump();
      });
    },
    aside(request) {
      return new Promise((resolve) => {
        queue.push({ linked: null, request, settle: resolve });
        void pump();
      });
    },
  };
}
