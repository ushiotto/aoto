// 画面からの依頼を、1 つずつ順に送る列。React にも Tauri にも時計にも依存しない (送り方と待ち方は引数で受け取る)。
import type { Request, View } from "../types";
import { createChains, type Chain } from "./chains";
import { attempt, filled, type Courier } from "./courier";
import { reloadsAfter, type Outcome } from "./refusal";
import type { AsideRequest } from "./request";
import { contentIn, lacks, withContent, type Content } from "./clipContent";

/**
 * 送る直前に作った依頼。null は、送れなかった (対象がもう無い)。`"nothing"` は、押したときも送るときも、することが
 * 無かった (端で押した −): 失われた操作ではないので、{@link Tally} のどの数にも入れない。`refused` は、できないと画面が知っていて、
 * わけを言うもの: することが無かったのと同じで、数に入れない。
 */
export type Built = Request | Refused | "nothing" | null;
/** 画面が送らなかった操作の、わけの文。 */
export interface Refused {
  refused: string;
}

/**
 * 依頼 1 つの行く末。送らなかったときは、アプリには何も届いていない。
 * `dropped` は、この依頼の答えのせいで送らないことになった、うしろで待っていた依頼の数。
 * `why` は、依頼を作れなかった理由。ほかの依頼の結果は、これを知らせないので、画面が必ず言う。
 */
export type Delivery =
  { sent: true; request: Request; outcome: Outcome; dropped: number } | { sent: false; why?: Unmade };

/** 依頼を作れなかった理由: 操作したクリップの、いまの中身を読めなかった・押したものが、もう無い (か、することが無くなった)。 */
export type Unmade = "unread" | "gone" | Refused;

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
   *
   * `fresh` なら、{@link Outbox.send} と同じく、`seen` だけを前提にする。
   */
  replace: (seen: View, what: Replaceable, build: (base: View) => Request | null, fresh?: boolean) => Promise<Delivery>;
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

/**
 * 列で待つ依頼。`chain` が null なら、文書の外の依頼 ({@link Outbox.aside}): どのつながりにも入らない。
 */
interface Entry {
  chain: Chain | null;
  /** 押したときに見ていた文書 (文書の外の依頼には、無い)。 */
  document: View["document"] | null;
  /** 押したときに見ていた、クリップの中身。元にする表示に中身が無ければ、作る前に足す。 */
  seen: Content | null;
  /** `seen` のクリップの、いまの中身を読めなかった。中身の要らない操作 (Undo など) は、そのまま送れる。 */
  unread?: true;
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

/** 文書の外の依頼の、どれにも同じところ。 */
const OUTSIDE = { chain: null, document: null, seen: null, what: null, counted: true } as const;

/** 答えを待っている依頼と、列で待つ依頼の数。 */
const pendingOf = (unanswered: Entry | null, queue: readonly Entry[]): Pending => ({
  unanswered: unanswered?.counted === true ? 1 : 0,
  queued: queue.filter(({ counted }) => counted).length,
});

/**
 * 依頼を作れなかった操作の行く末。押した操作が失われているなら、必ず理由を付ける。付けないのは、押したときにも、することが
 * 無かったものと、文書の外の依頼で、することが無かったもの (つながりが無い) だけ。
 */
function unmade({ chain: own, unread }: Entry, built: Exclude<Built, Request>): Extract<Delivery, { sent: false }> {
  if (unread) return { sent: false, why: "unread" };
  if (built !== null && typeof built === "object") return { sent: false, why: built };
  return built === null && own !== null ? { sent: false, why: "gone" } : { sent: false };
}

/**
 * 依頼を作る元の表示に、押したときに見ていたクリップの中身が無ければ、足す (前の答えには、付いていないことがある)。あいだに
 * 変わっていなければ、見ていたものがいまの中身。変わっていれば読む。待つことがなければ null。
 */
const fillFor = (courier: Courier, entry: Entry): Promise<void> | null => {
  const { chain: own, seen } = entry;
  if (own === null || seen === null || !lacks(own.base, seen.clip.id)) return null;
  own.base = withContent(own.base, seen);
  if (!lacks(own.base, seen.clip.id)) return null;
  entry.seen = null;
  return (async () => {
    const base = await filled(courier, own.base, seen.clip.id);
    if (base === null) entry.unread = true;
    else own.base = base;
  })();
};

/** 数に入れるときの、依頼の行く末。 */
function fateOf(delivery: Delivery): keyof Tally {
  if (!delivery.sent) return "unsent";
  if (delivery.outcome.ok) return "done";
  return delivery.outcome.refusal.kind === "outcome_unknown" ? "unknown" : "refused";
}

/** `queue` のうち、`outcome` が `entry` の答えのとき、もう送らない依頼。 */
function doomedBy(queue: readonly Entry[], { chain: own, what }: Entry, outcome: Outcome): readonly Entry[] {
  if (outcome.ok)
    return own === null ? [] : queue.filter((entry) => entry.chain === own && entry.document !== outcome.view.document);
  if (reloadsAfter(outcome.refusal)) return queue.slice();
  const waiting = queue.map((entry) => ({ entry, touches: entry.what?.touches ?? [] }));
  return dependents(what?.touches ?? [], waiting).map(({ entry }) => entry);
}

/**
 * 前提 (文書と revision) と、相対的な操作の元にする値は、こう決める。
 *
 * - 操作は、押したときに見ていた表示 (`seen`) から始まる「つながり」に入る。答えを待つあいだに続けて押した操作は、
 *   同じつながりの続き: 前の自分の依頼が通ったあとの表示を、前提にも、値の元にもする (＋ を 3 回押せば 3 つ進む)。
 *   前の依頼が通らなかったら、何も変わっていないので、同じ表示のまま続ける。
 * - 押したときの表示が、つながりの知っているどの表示よりも新しければ (CLI の変更が先に描かれた、読み直した)、
 *   そこから新しいつながりを始める: 見て押したものを、そのまま前提にする。あとから届いた表示の revision を、
 *   それより前に押した操作に付け替えることはしない。ただし、新しく見えたのが、自分の依頼の結果だけだったと、その答えで分かったら
 *   (src/logic/chains.ts の `sawOwnOnly`)、もとのつながりの続きに戻す: あいだで待っていた自分の操作が revision を進めても、断られない。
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
  const chains = createChains();
  /** 最後に通った、文書の外の依頼 ({@link Outbox.aside}) の答え。 */
  let answered: View | null = null;
  /** 列が空になるのを待っている人たち ({@link Outbox.idle})。 */
  const watchers: { tally: Tally; resolve: (tally: Tally) => void }[] = [];

  /** 依頼 1 つの行く末を、待っている人たちの数に入れる。 */
  const count = ({ counted }: Entry, delivery: Delivery) => {
    if (counted) for (const { tally } of watchers) tally[fateOf(delivery)] += 1;
  };

  /** 答えのあと、送らないことになった依頼を列から除く。その数を返す。 */
  const dropAfter = (entry: Entry, outcome: Outcome): number => {
    const doomed = new Set(doomedBy(queue, entry, outcome));
    queue.splice(0, queue.length, ...queue.filter((waiting) => !doomed.has(waiting)));
    for (const waiting of doomed) {
      count(waiting, { sent: false });
      waiting.settle({ sent: false });
    }
    return doomed.size;
  };

  const pump = async () => {
    if (running) return;
    running = true;
    for (let entry = queue[0]; entry !== undefined; entry = queue[0]) {
      const own = entry.chain;
      // 足すあいだに入れ替わることがある (つまみの値)。列から出す前に足し、いま待っているものを見直す。
      const filling = fillFor(courier, entry);
      if (filling !== null) {
        // oxlint-disable-next-line no-await-in-loop -- 依頼は 1 つずつ順に送る
        await filling;
        continue;
      }
      queue.shift();
      const request = entry.next();
      if (request === null || request === "nothing" || "refused" in request) {
        const unsent = unmade(entry, request);
        if (request === null || unsent.why === "unread") count(entry, unsent);
        entry.settle(unsent);
        continue;
      }
      unanswered = entry;
      // oxlint-disable-next-line no-await-in-loop -- 依頼は 1 つずつ順に送る。前の答えが、次の依頼の前提になる
      const outcome = await attempt(courier, request, entry.quiet);
      unanswered = null;
      // つながりの前提を進めるのは、文書の依頼の答えだけ。
      if (outcome.ok) {
        if (own === null) answered = outcome.view;
        else chains.advance(own, request, outcome.view, queue);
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
    const own = chains.enter(seen, fresh);
    return new Promise((resolve) => {
      const entry = {
        chain: own,
        document: seen.document,
        seen: contentIn(seen),
        next: () => build(entry.chain.base),
        what,
        counted,
        settle: resolve,
      };
      queue.push(entry);
      void pump();
    });
  };

  return {
    send: (seen, build, fresh = false, counted = true) => enqueue(seen, build, { fresh, counted }),
    replace(seen, what, build, fresh = false) {
      if (queue.at(-1)?.what?.same === what.same) queue.pop()?.settle({ sent: false });
      return enqueue(seen, build, { fresh, what });
    },
    aside(build, quiet = false) {
      return new Promise((resolve) => {
        queue.push({
          ...OUTSIDE,
          next: () => build(answered),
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
