// 1 つずつ順に進める操作の列。React にも Tauri にも依存しない。
//
// 依頼の列 (outbox.ts) は、送るものが決まった依頼を並べる。ここに並ぶのは、前の操作が終わったあとの状態を読んでから、何を送るかを決める
// 操作 (プリセット)。まだ依頼になっていないので、依頼の列からは見えない: 窓を閉じる前に待つもの・数えるものとして、足し合わせる ({@link joined})。
import type { Outbox, Tally } from "./outbox";

/** 操作 1 つの行く末。 */
export type Fate = keyof Tally;

export interface Line {
  /** 操作を並べる。`work` が投げたら `failed` を呼び、通らなかったものと数える。 */
  act: (work: () => Promise<Fate>, failed: (error: unknown) => void) => void;
  /** 読むだけのものを並べる。失われても困らないので、数えない。 */
  read: (work: () => Promise<void>) => void;
  /** 終わっていない操作の数 (進めているものも)。 */
  pending: () => number;
  /** 操作がなくなるのを待つ。返すのは、待ちはじめてから終わったものの、行く末の数。もう無ければ、すぐ返る。 */
  idle: () => Promise<Tally>;
}

const nothing = (): Tally => ({ done: 0, refused: 0, unknown: 0, unsent: 0 });

export function createLine(): Line {
  let last: Promise<void> = Promise.resolve();
  let acts = 0;
  const watchers: { tally: Tally; resolve: (tally: Tally) => void }[] = [];
  const over = (fate: Fate) => {
    acts -= 1;
    for (const { tally } of watchers) tally[fate] += 1;
    if (acts === 0) for (const { tally, resolve } of watchers.splice(0)) resolve(tally);
  };
  /** 前のものが終わってから始める。1 つが失敗しても、次は進む。 */
  const push = (work: () => Promise<void>) => {
    last = last.then(work).catch(() => {});
  };
  return {
    act(work, failed) {
      acts += 1;
      push(async () => {
        try {
          over(await work());
        } catch (error) {
          over("refused");
          failed(error);
        }
      });
    },
    read: push,
    pending: () => acts,
    idle() {
      const tally = nothing();
      if (acts === 0) return Promise.resolve(tally);
      return new Promise((resolve) => {
        watchers.push({ tally, resolve });
      });
    },
  };
}

/** 依頼の列と、操作の列を、1 つの列として数える・待つ。操作が送った依頼は、操作のほうだけで数える ({@link Outbox.send} の `counted`)。 */
export const joined = (
  outbox: Pick<Outbox, "pending" | "idle">,
  line: Pick<Line, "pending" | "idle">,
): Pick<Outbox, "pending" | "idle"> => ({
  pending() {
    const { unanswered, queued } = outbox.pending();
    return { unanswered, queued: queued + line.pending() };
  },
  async idle() {
    const [sent, acted] = await Promise.all([outbox.idle(), line.idle()]);
    return {
      done: sent.done + acted.done,
      refused: sent.refused + acted.refused,
      unknown: sent.unknown + acted.unknown,
      unsent: sent.unsent + acted.unsent,
    };
  },
});
