// 依頼の列 (src/logic/outbox.ts) で待つもの 1 つと、その行く末の決め方。
import type { Request, View } from "../types";
import type { Chain } from "./chains";
import type { SeenPart } from "./filling";
export type { Delivery } from "./outbox";
import type { Built, Delivery, Pending, Replaceable, Tally } from "./outbox";
import { reloadsAfter, type Outcome } from "./refusal";
import { STOP_SONG } from "./request";
import { stopsOf, unconditional, voiceOf, type Voice } from "./silencing";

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
 * 列で待つ依頼。`chain` が null なら、文書の外の依頼 (`Outbox.aside`): どのつながりにも入らない。
 */
export interface Entry {
  chain: Chain | null;
  /** 押したときに見ていた文書 (文書の外の依頼には、無い)。 */
  document: View["document"] | null;
  /** 押したときに見ていた、クリップの中身と、線の点。元にする表示に無ければ、作る前に足す。 */
  seen: readonly SeenPart[];
  /** `seen` のどれかの、いまの中身を読めなかった。中身の要らない操作 (Undo など) は、そのまま送れる。 */
  unread?: true;
  /** 送る直前に、送る依頼を作る。送るものが無ければ null。 */
  next: () => Built;
  /** 値の置き換えができる依頼なら、何を動かしているか (`Outbox.replace`)。 */
  what: Replaceable | null;
  /** 数に入れるか (`Outbox.send`)。 */
  counted: boolean;
  /** 押したときの意味で、音をどうするか。文書の外の依頼は、いま作るとどうなるか。 */
  voice: () => Voice;
  /** 答えが遅くても、知らせない。 */
  quiet?: boolean;
  settle: (delivery: Delivery) => void;
}

/** 文書の外の依頼の、どれにも同じところ。 */
export const OUTSIDE = { chain: null, document: null, seen: [], what: null, counted: true } as const;

/**
 * `entry` の、いま送る依頼。順番どおりに送るときも、追い越すとき (src/logic/hurry.ts) も、ここで作る。必ず音を止めるものは、前提を外す。
 * 曲を止めるつもりのものは、押したのが逆にする操作 (スペースキー) でも、停止として送る: 前提なしで逆にすると、届くまでにほかの誰かが
 * 止めていたら、鳴らし始める。文書の外の依頼は、作るのが 1 度で済むように、作ったものから見分ける。
 */
export function requestOf(entry: Entry): Built {
  if (entry.chain !== null && stopsOf(entry.voice()).includes("song")) return STOP_SONG;
  const request = entry.next();
  if (!isRequest(request)) return request;
  return unconditional(request, entry.chain === null ? voiceOf(request) : entry.voice());
}

/** 答えを待っている依頼と、列で待つ依頼の数。 */
export const pendingOf = (unanswered: readonly Entry[], queue: readonly Entry[]): Pending => ({
  unanswered: unanswered.filter(({ counted }) => counted).length,
  queued: queue.filter(({ counted }) => counted).length,
});

/**
 * 依頼を作れなかった操作の行く末。押した操作が失われているなら、必ず理由を付ける。付けないのは、押したときにも、することが
 * 無かったものと、文書の外の依頼で、することが無かったもの (つながりが無い) だけ。
 */
export function unmade(
  { chain: own, unread }: Entry,
  built: Exclude<Built, Request>,
): Extract<Delivery, { sent: false }> {
  if (unread) return { sent: false, why: "unread" };
  if (built !== null && typeof built === "object") return { sent: false, why: built };
  return built === null && own !== null ? { sent: false, why: "gone" } : { sent: false };
}

export const isRequest = (built: Built): built is Request =>
  built !== null && typeof built === "object" && !("refused" in built);

/** 数に入れるときの、依頼の行く末。 */
export function fateOf(delivery: Delivery): keyof Tally {
  if (!delivery.sent) return "unsent";
  if (delivery.outcome.ok) return "done";
  return delivery.outcome.refusal.kind === "outcome_unknown" ? "unknown" : "refused";
}

/** `queue` のうち、`outcome` が `entry` の答えのとき、もう送らない依頼。 */
export function doomedBy(queue: readonly Entry[], { chain: own, what }: Entry, outcome: Outcome): readonly Entry[] {
  if (outcome.ok)
    return own === null ? [] : queue.filter((entry) => entry.chain === own && entry.document !== outcome.view.document);
  if (reloadsAfter(outcome.refusal)) return queue.slice();
  const waiting = queue.map((entry) => ({ entry, touches: entry.what?.touches ?? [] }));
  return dependents(what?.touches ?? [], waiting).map(({ entry }) => entry);
}

export const emptyTally = (): Tally => ({ done: 0, refused: 0, unknown: 0, unsent: 0 });

/** 依頼を終わらせる口と、その行く末を数える口。 */
export interface Ledger {
  drop: (unwanted: readonly Entry[]) => number;
  giveUp: (entry: Entry, built: Exclude<Built, Request>) => void;
  finish: (entry: Entry, delivery: Delivery) => void;
  /** ここから、列が空になる ({@link Ledger.emptied}) までに終わったものの数。 */
  idle: () => Promise<Tally>;
  emptied: () => void;
}

export function createLedger(queue: Entry[]): Ledger {
  /** 列が空になるのを待っている人たち (`Outbox.idle`)。 */
  const watchers: { tally: Tally; resolve: (tally: Tally) => void }[] = [];

  /** 依頼 1 つの行く末を、待っている人たちの数に入れる。 */
  const count = ({ counted }: Entry, delivery: Delivery) => {
    if (counted) for (const { tally } of watchers) tally[fateOf(delivery)] += 1;
  };

  /** 送らないことになった依頼を列から除く。その数を返す。 */
  const drop = (unwanted: readonly Entry[]): number => {
    const doomed = new Set(unwanted);
    queue.splice(0, queue.length, ...queue.filter((waiting) => !doomed.has(waiting)));
    for (const waiting of doomed) {
      count(waiting, { sent: false });
      waiting.settle({ sent: false });
    }
    return doomed.size;
  };

  /** 作れなかった依頼を終わらせる。 */
  const giveUp = (entry: Entry, built: Exclude<Built, Request>) => {
    const unsent = unmade(entry, built);
    if (built === null || unsent.why === "unread") count(entry, unsent);
    entry.settle(unsent);
  };

  const finish = (entry: Entry, delivery: Delivery) => {
    count(entry, delivery);
    entry.settle(delivery);
  };

  const idle = () =>
    new Promise<Tally>((resolve) => {
      watchers.push({ tally: emptyTally(), resolve });
    });
  const emptied = () => {
    for (const watcher of watchers.splice(0)) watcher.resolve(watcher.tally);
  };
  return { drop, giveUp, finish, idle, emptied };
}

/**
 * `entry` の行く末で、列から除くもの (`lost`) と、そのなかで、音を止めるので捨てずにすぐ送るもの (`stops`): 止めるのに、見ていた状態が
 * 違っていてもよい。
 */
export function sweptBy(queue: readonly Entry[], entry: Entry, outcome: Outcome): { stops: Entry[]; lost: Entry[] } {
  const doomed = doomedBy(queue, entry, outcome);
  const isStop = ({ voice }: Entry) => stopsOf(voice()).length > 0;
  return { stops: doomed.filter((one) => isStop(one)), lost: doomed.filter((one) => !isStop(one)) };
}
