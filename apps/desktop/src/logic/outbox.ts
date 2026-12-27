// 画面からの依頼を、1 つずつ順に送る列。React にも Tauri にも時計にも依存しない (送り方と待ち方は引数で受け取る)。
import type { Request, View } from "../types";
import { reloadsAfter, type Outcome } from "./refusal";
import type { AsideRequest } from "./request";
import { isNewer } from "./viewOrder";

/** 答えを待ちはじめてから、下の帯に「応答待ち」と出すまで (ミリ秒)。 */
export const WAITING_NOTICE_MS = 400;
/**
 * 送る直前に作った依頼。null は、送れなかった (対象がもう無い)。`"nothing"` は、押したときも送るときも、することが
 * 無かった (端で押した −): 失われた操作ではないので、{@link Tally} のどの数にも入れない。
 */
export type Built = Request | "nothing" | null;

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

/** いま列にある依頼の数。 */
export interface Pending {
  /** 送って、答えを待っている依頼 (0 か 1)。 */
  unanswered: number;
  /** まだ送っていない依頼。 */
  queued: number;
}

/** 列が空になるまでに終わった依頼の、行く末の数。 */
export interface Tally {
  /** 送って、通った。 */
  done: number;
  /** 送ったが、断られた。 */
  refused: number;
  /** 送ったが、答えが無い (実行されたか分からない)。 */
  unknown: number;
  /** 送らなかった (前の依頼が読み直しになった、文書が替わった、対象がもう無い)。 */
  unsent: number;
}

export interface Outbox {
  /**
   * 依頼を 1 つ、前の依頼の答えが返ってから送る。
   *
   * - `seen` は、操作したときに画面に出ていた表示。
   * - `build` は、前提にする表示を受け取って依頼を作る (その表示の文書と revision を前提に添える)。送るものが無ければ null。
   * - `fresh` は、`seen` だけを前提にするか。新規・開く・保存は、確かめたときに見ていたものだけを前提にする。
   * - `counted` が偽なら、{@link Outbox.pending} にも {@link Tally} にも入れない: 頼んだ操作のほうで数えている (src/logic/line.ts)。
   */
  send: (seen: View, build: (base: View) => Built, fresh?: boolean, counted?: boolean) => Promise<Delivery>;
  /**
   * つまみの、絶対値の依頼を 1 つ送る ({@link Replaceable})。
   *
   * まだ送っていない同じ `same` の依頼が、列の **いちばんうしろ** にあれば、それと入れ替わる: 送るのは最新の値だけ。
   * うしろでなければ (保存・停止・Undo・ほかの操作が、あとに並んでいる)、入れ替えずに並ぶ。先に頼んだ操作を追い越さない。
   * 入れ替えられた依頼は `{ sent: false }` で終わる。失われた操作ではないので、どの数にも入れない。
   *
   * 断られたら、その値の上に重ねた、まだ送っていない依頼 ({@link dependents}) を、次を送る前に列から除く。ほかの操作は残す。
   */
  replace: (seen: View, what: Replaceable, build: (base: View) => Request | null) => Promise<Delivery>;
  /**
   * 文書の外の依頼 (アプリの設定) を 1 つ、同じ列の順番で送る。前提 (文書と revision) を持たないので、どのつながりにも
   * 入らない: その答えが運んでくる表示は、だれも見て押していない。文書の依頼の前提にも、値の元にもしない。
   *
   * `build` は、送る直前に依頼を作る。受け取るのは、最後に通った文書の外の依頼の答え (まだ無ければ null):
   * 続けて選んだ設定は、前の依頼が通ったあとの設定から作る。送るものが無ければ null。
   * `quiet` なら、答えが遅くても {@link Courier.waiting} に知らせない。
   */
  aside: (build: (answered: View | null) => AsideRequest | null, quiet?: boolean) => Promise<Delivery>;
  /** いま列にある依頼の数 (窓を閉じる前に、待つものがあるかを見る)。 */
  pending: () => Pending;
  /**
   * 列が空になるのを待つ。返すのは、待ちはじめてから空になるまでに終わった依頼の行く末の数。
   * もう空なら、すぐ返る。待つあいだに足された依頼も、数に入る。
   */
  idle: () => Promise<Tally>;
}

/** 絶対値の依頼が、何を動かしているか。 */
export interface Replaceable {
  /** ジェスチャーの合言葉 (デバイス・パラメータ・ドラッグの組)。同じなら、未送信の前の値と入れ替わる。 */
  same: string;
  /** 書き換える値の名前 (デバイスとパラメータの組)。 */
  touches: readonly string[];
}

/**
 * `touches` の値の上に重ねたもの: 同じ値に触れるものと、さらにその上に重ねたもの。`later` は古い順。
 * 絶対値は、そのとき画面に出ていた値から決めるので、下の値が通らなければ、上のものも、見ていた値から決めたことにならない。
 */
export function dependents<T extends { touches: readonly string[] }>(
  touches: readonly string[],
  later: readonly T[],
): T[] {
  const reached = new Set(touches);
  return later.filter((one) => {
    const based = one.touches.some((name) => reached.has(name));
    if (based) for (const name of one.touches) reached.add(name);
    return based;
  });
}

/** 続けて出した自分の依頼のつながり。`base` は、その最後の依頼が通ったあとの表示 (まだ無ければ、始めたときの表示)。 */
interface Chain {
  base: View;
}

/**
 * 列で待つ依頼。`chain` が null なら、文書の外の依頼 ({@link Outbox.aside}): どのつながりにも入らない。
 */
interface Entry {
  chain: Chain | null;
  /** 押したときに見ていた文書 (文書の外の依頼には、無い)。 */
  document: View["document"] | null;
  /** 送る直前に、送る依頼を作る。送るものが無ければ null。 */
  next: () => Built;
  /** 値の置き換えができる依頼なら、何を動かしているか ({@link Outbox.replace})。 */
  what: Replaceable | null;
  /** 数に入れるか ({@link Outbox.send})。 */
  counted: boolean;
  /** 答えが遅くても、知らせない。 */
  quiet?: boolean;
  settle: (delivery: Delivery) => void;
}

/** 答えを待っている依頼と、列で待つ依頼の数。 */
const pendingOf = (unanswered: Entry | null, queue: readonly Entry[]): Pending => ({
  unanswered: unanswered?.counted === true ? 1 : 0,
  queued: queue.filter(({ counted }) => counted).length,
});

/** 数に入れるときの、依頼の行く末。 */
function fateOf(delivery: Delivery): keyof Tally {
  if (!delivery.sent) return "unsent";
  if (delivery.outcome.ok) return "done";
  return delivery.outcome.refusal.kind === "outcome_unknown" ? "unknown" : "refused";
}

const unknown = (message: string): Outcome => ({ ok: false, refusal: { kind: "outcome_unknown", message } });

/** 依頼を送って、答えを待つ。待ちすぎたら、待つのをやめる。 */
const attempt = (courier: Courier, request: Request, quiet = false): Promise<Outcome> =>
  new Promise((resolve) => {
    const timers: (() => void)[] = [];
    const finish = (outcome: Outcome) => {
      for (const cancel of timers.splice(0)) cancel();
      resolve(outcome);
    };
    timers.push(
      courier.after(WAITING_NOTICE_MS, () => {
        if (!quiet) courier.waiting(request);
      }),
      courier.after(ANSWER_TIMEOUT_MS, () => {
        finish(unknown(`no answer within ${ANSWER_TIMEOUT_MS / 1000} s`));
      }),
    );
    courier.execute(request).then(finish, (error: unknown) => {
      finish(unknown(error instanceof Error ? error.message : String(error)));
    });
  });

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
  /** 送って、答えを待っている依頼。 */
  let unanswered: Entry | null = null;
  let chain: Chain | null = null;
  /** 最後に通った、文書の外の依頼 ({@link Outbox.aside}) の答え。 */
  let answered: View | null = null;
  /** 列が空になるのを待っている人たち ({@link Outbox.idle})。 */
  const watchers: { tally: Tally; resolve: (tally: Tally) => void }[] = [];

  /** 依頼 1 つの行く末を、待っている人たちの数に入れる。 */
  const count = ({ counted }: Entry, delivery: Delivery) => {
    if (counted) for (const { tally } of watchers) tally[fateOf(delivery)] += 1;
  };

  /** 待っている依頼を、送らないことにする。 */
  const drop = (entries: Entry[]): number => {
    for (const entry of entries) {
      count(entry, { sent: false });
      entry.settle({ sent: false });
    }
    return entries.length;
  };

  /** `outcome` が `entry` の答えのとき、もう送らない依頼。 */
  const doomedBy = ({ chain: own, what }: Entry, outcome: Outcome): Entry[] => {
    if (outcome.ok)
      return own === null
        ? []
        : queue.filter((entry) => entry.chain === own && entry.document !== outcome.view.document);
    if (reloadsAfter(outcome.refusal)) return queue.slice();
    const waiting = queue.map((entry) => ({ entry, touches: entry.what?.touches ?? [] }));
    return dependents(what?.touches ?? [], waiting).map(({ entry }) => entry);
  };

  /** 答えのあと、送らないことになった依頼を列から除く。その数を返す。 */
  const dropAfter = (entry: Entry, outcome: Outcome): number => {
    const doomed = new Set(doomedBy(entry, outcome));
    queue.splice(0, queue.length, ...queue.filter((waiting) => !doomed.has(waiting)));
    return drop([...doomed]);
  };

  const pump = async () => {
    if (running) return;
    running = true;
    for (let entry = queue.shift(); entry !== undefined; entry = queue.shift()) {
      const own = entry.chain;
      const request = entry.next();
      if (request === null || request === "nothing") {
        if (request === null) count(entry, { sent: false });
        entry.settle({ sent: false });
        continue;
      }
      unanswered = entry;
      // oxlint-disable-next-line no-await-in-loop -- 依頼は 1 つずつ順に送る。前の答えが、次の依頼の前提になる
      const outcome = await attempt(courier, request, entry.quiet);
      unanswered = null;
      // つながりの前提を進めるのは、文書の依頼の答えだけ。
      if (outcome.ok) {
        if (own === null) answered = outcome.view;
        else own.base = outcome.view;
      }
      const delivery: Delivery = { sent: true, request, outcome, dropped: dropAfter(entry, outcome) };
      count(entry, delivery);
      entry.settle(delivery);
    }
    running = false;
    for (const watcher of watchers.splice(0)) watcher.resolve(watcher.tally);
  };

  /** 文書の依頼を、列のうしろに並べる。 */
  const enqueue = (
    seen: View,
    build: (base: View) => Built,
    { fresh, what = null, counted = true }: { fresh: boolean; what?: Replaceable | null; counted?: boolean },
  ): Promise<Delivery> => {
    const continued = fresh || chain?.base.document !== seen.document || isNewer(seen, chain.base) ? null : chain;
    const own = continued ?? { base: seen };
    chain = own;
    return new Promise((resolve) => {
      queue.push({ chain: own, document: seen.document, next: () => build(own.base), what, counted, settle: resolve });
      void pump();
    });
  };

  return {
    send: (seen, build, fresh = false, counted = true) => enqueue(seen, build, { fresh, counted }),
    replace(seen, what, build) {
      if (queue.at(-1)?.what?.same === what.same) queue.pop()?.settle({ sent: false });
      return enqueue(seen, build, { fresh: false, what });
    },
    aside(build, quiet = false) {
      return new Promise((resolve) => {
        queue.push({
          chain: null,
          document: null,
          next: () => build(answered),
          what: null,
          counted: true,
          quiet,
          settle: resolve,
        });
        void pump();
      });
    },
    pending: () => pendingOf(unanswered, queue),
    idle() {
      const tally: Tally = { done: 0, refused: 0, unknown: 0, unsent: 0 };
      if (!running) return Promise.resolve(tally);
      return new Promise((resolve) => {
        watchers.push({ tally, resolve });
      });
    },
  };
}
