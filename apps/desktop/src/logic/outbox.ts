// 画面からの依頼を、1 つずつ順に送る列。React にも Tauri にも時計にも依存しない (送り方と待ち方は引数で受け取る)。
import type { Request, View } from "../types";
import { createAnswered, createChains } from "./chains";
import { attempt, type Courier } from "./courier";
import { fillFor, partsSeen } from "./filling";
import { createRush, meant, PATIENCE_MS } from "./hurry";
import type { Outcome } from "./refusal";
import type { AsideRequest } from "./request";
import type { SentCommand } from "./action";
import { stopsOf, voiceOf, voiceOfCommand, type Voice } from "./silencing";
import { createLedger, doomedBy, emptyTally, isRequest, OUTSIDE, pendingOf, type Entry } from "./waiting";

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
 * `hurried` は、前の依頼の答えを待たずに送ったもの ({@link Outbox} の、音を止める依頼)。
 * `why` は、依頼を作れなかった理由。ほかの依頼の結果は、これを知らせないので、画面が必ず言う。
 */
export type Delivery =
  { sent: true; request: Request; outcome: Outcome; dropped: number; hurried?: true } | { sent: false; why?: Unmade };

/** 依頼を作れなかった理由: 操作したクリップの、いまの中身を読めなかった・押したものが、もう無い (か、することが無くなった)。 */
export type Unmade = "unread" | "gone" | Refused;

/** いま列にある依頼の数。 */
export interface Pending {
  /** 送って、答えを待っている依頼 (0 か 1 と、追い越して送った停止)。 */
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
   * - `type` は、押したときに送るつもりだった Command。音を止めるもの (src/logic/silencing.ts) は、列が進まなければ追い越す。
   */
  send: (
    seen: View,
    build: (base: View) => Built,
    fresh?: boolean,
    counted?: boolean,
    type?: SentCommand["type"],
  ) => Promise<Delivery>;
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
   * 続けて選んだ設定は、前の依頼が通ったあとの設定から作る。送るものが無ければ null。並べるときにも 1 度作り、音を止めるものかを見る。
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
 * - 音を止める依頼 (src/logic/silencing.ts) は、{@link PATIENCE_MS} たっても送れなければ、列を追い越して送る (src/logic/hurry.ts)。
 *   前の依頼が読み直しになって、待っていたものを捨てるときも、止める依頼だけは捨てずに、その場で送る。
 *   前に並んでいた、同じ音を出す依頼は送らず、数に入れる。編集は残す。止める依頼の答えが返るまで、次は送らない: あとで頼んだ起動が、
 *   停止より先に届かないように。もう送ってあった起動は、アプリが断る (`SendTurn`)。
 */
export function createOutbox(courier: Courier): Outbox {
  const queue: Entry[] = [];
  let running = false;
  /** 送って、答えを待っている依頼。 */
  let unanswered: Entry | null = null;
  const chains = createChains();
  const answered = createAnswered();
  const { drop, giveUp, finish, idle, emptied } = createLedger(queue);
  const { rushing, rush } = createRush({ courier, queue, drop, finish, remember: answered.remember });

  /** 列に並べる。止めるものなら、長く待たせない。`entry` そのものを並べる (つながりは、あとで書き換わる)。 */
  const line = (entry: Omit<Entry, "settle">, resolve: (delivery: Delivery) => void) => {
    const settle = (delivery: Delivery) => {
      cancel();
      resolve(delivery);
    };
    const own: Entry = Object.assign(entry, { settle });
    const cancel = courier.after(PATIENCE_MS, () => {
      rush(own);
    });
    queue.push(own);
    void pump();
  };

  const pump = async () => {
    if (running) return;
    running = true;
    for (;;) {
      // 停止のあとに頼んだものは、停止が済んでから。
      // oxlint-disable-next-line no-await-in-loop -- 依頼は 1 つずつ順に送る
      while (rushing.size > 0) await Promise.all(rushing.values());
      const [entry] = queue;
      if (entry === undefined) break;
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
      if (!isRequest(request)) {
        giveUp(entry, request);
        continue;
      }
      unanswered = entry;
      // oxlint-disable-next-line no-await-in-loop -- 依頼は 1 つずつ順に送る。前の答えが、次の依頼の前提になる
      const outcome = await attempt(courier, request, entry.quiet);
      unanswered = null;
      // つながりの前提を進めるのは、文書の依頼の答えだけ。
      if (outcome.ok) {
        if (own === null) answered.remember(outcome.view);
        else chains.advance(own, request, outcome.view, queue);
      }
      const doomed = doomedBy(queue, entry, outcome);
      // 音を止めるものは、見ていた状態が違っていても捨てない。残して、すぐに送る。
      const silencing = doomed.filter(({ voice }) => stopsOf(voice()).length > 0);
      finish(entry, { sent: true, request, outcome, dropped: drop(doomed.filter((one) => !silencing.includes(one))) });
      for (const stop of silencing) rush(stop);
    }
    running = false;
    emptied();
  };

  /** 文書の依頼を、列のうしろに並べる。 */
  const enqueue = (
    seen: View,
    build: (base: View) => Built,
    {
      fresh,
      what = null,
      counted = true,
      voice = null,
    }: Pick<Partial<Entry>, "what" | "counted"> & { fresh: boolean; voice?: Voice },
  ): Promise<Delivery> => {
    const own = chains.enter(seen, fresh);
    return new Promise((resolve) => {
      const pressed = meant(voice, queue, seen.runtime.transport.playing);
      const entry = {
        chain: own,
        document: seen.document,
        seen: partsSeen(seen),
        next: () => build(entry.chain.base),
        what,
        counted,
        voice: () => pressed,
      };
      line(entry, resolve);
    });
  };

  return {
    send: (seen, build, fresh = false, counted = true, type) =>
      enqueue(seen, build, { fresh, counted, voice: type === undefined ? null : voiceOfCommand(type) }),
    replace(seen, what, build, fresh = false) {
      if (queue.at(-1)?.what?.same === what.same) queue.pop()?.settle({ sent: false });
      return enqueue(seen, build, { fresh, what });
    },
    aside(build, quiet = false) {
      const next = () => build(answered.latest());
      const voice = () => {
        const request = next();
        return request === null ? null : voiceOf(request);
      };
      return new Promise((resolve) => {
        line({ ...OUTSIDE, next, quiet, voice }, resolve);
      });
    },
    pending: () => pendingOf([...rushing.keys(), ...(unanswered === null ? [] : [unanswered])], queue),
    idle: () => (running ? idle() : Promise.resolve(emptyTally())),
  };
}
