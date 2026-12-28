// 掴んでいた手を放したことを、エンベロープを書く側 (アプリ) に伝える。伝わるまで覚えているのは、ここだけ。React にも時計にも依存しない。
//
// 伝えなければ、アプリは、まだ掴んでいると思っている。だから、確かな答えが無ければ伝え直すが、いつ伝え直すかは、時間だけで決める: 表示が
// 届くたびに伝え直すと、断りが読み直しになり、読んだ答えがまた伝え直させて、間をあけずにくり返す。
import type { FailureKind, View } from "../types";
import type { Courier } from "./courier";
import type { Built, Delivery } from "./outbox";

/** 放した手。 */
export interface LetGo {
  /** ジェスチャーの合言葉。 */
  key: string;
  /** 放した時刻。 */
  at: number;
  /** 掴んでいた文書。 */
  document: View["document"];
  /** 動かしていた値の名前 (src/logic/hand.ts の `Edit`)。 */
  touches: readonly string[];
}

/**
 * 確かな答えの無かったあと、もう 1 度伝えるまでの間 (ミリ秒)。使い切ったら、やめる: アプリは、掴んだまま何も届かない手を、60 秒で自分から
 * 放したことにする (crates/aoto-app/src/writing.rs の `LET_GO_HELD_MS`)。
 */
export const TELL_AGAIN_MS: readonly number[] = [1000, 2000, 4000, 8000, 16_000, 32_000];

/** 依頼が実行されたか分からないか、もう 1 度頼めば通るかもしれない断り。 */
const UNSURE: ReadonlySet<FailureKind> = new Set(["stale", "outcome_unknown", "timeout", "busy", "quitting"]);

/** アプリが、依頼を受け取って、確かに答えたか。 */
const isAnswered = (delivery: Delivery): boolean =>
  delivery.sent && (delivery.outcome.ok || !UNSURE.has(delivery.outcome.refusal.kind));

/** 依頼を列に並べて、行く末を待つ。 */
type Send = (build: (base: View) => Built) => Promise<Delivery>;

export interface Farewells {
  /** `hand` を放したことを、`send` で、伝わるまで伝える。`request` は、その依頼。もう関係がなければ `"nothing"`。 */
  tell: (hand: LetGo, request: (base: View) => Built, send: Send) => void;
  /** `isOver` のものは、伝え直すのを、すぐにやめる。1 度めは、それでも伝える: 放した時刻は、ほかの依頼からは分からない。 */
  end: (isOver: (hand: LetGo) => boolean) => void;
}

interface Leaving {
  hand: LetGo;
  request: (base: View) => Built;
  send: Send;
  /** もう伝え直さない。 */
  over: boolean;
  /** 次に伝えるのを待っていれば、それをやめる。 */
  cancel: () => void;
}

export function createFarewells(after: Courier["after"]): Farewells {
  /** 伝えているところのもの。 */
  const leaving = new Set<Leaving>();

  const tell = async (one: Leaving, tries: number): Promise<void> => {
    const built: Built[] = [];
    const delivery = await one.send((base) => {
      const request = one.over && tries > 0 ? "nothing" : one.request(base);
      built.push(request);
      return request;
    });
    const wait = TELL_AGAIN_MS[tries];
    // 前の依頼が断られて、作られないまま列から除かれた。まだ頼んでいないので、待たずに並べ直す。
    if (built.length === 0) await tell(one, tries);
    else if (one.over || wait === undefined || built.includes("nothing") || isAnswered(delivery)) leaving.delete(one);
    else one.cancel = after(wait, () => void tell(one, tries + 1));
  };

  return {
    tell(hand, request, send) {
      const one = { hand, request, send, over: false, cancel: () => {} };
      leaving.add(one);
      void tell(one, 0);
    },
    end(isOver) {
      for (const one of leaving) {
        if (one.over || !isOver(one.hand)) continue;
        one.over = true;
        one.cancel();
      }
    },
  };
}
