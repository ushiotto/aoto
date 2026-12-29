// 窓を閉じる手順 (src/logic/close.ts) のテストが使う、アプリ役・依頼の列・時計。どれも、テストが決める。
import { vi } from "vitest";
import { createCloser, type CloseState } from "../logic/close";
import type { Laid } from "../logic/performing";
import type { Delivery, Pending, Tally } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { DocumentRequest } from "../logic/request";
import type { FailureKind, Request, View } from "../types";

export const refused = (kind: FailureKind, message: string): Outcome => ({
  ok: false,
  refusal: { kind, message },
});

/** 手順のひと続きが進みきるのに、十分な回数 (手順は、依頼 1 つにつき数回しか待たない)。 */
const HOPS = 200;

/** 手順の続き (約束の連なり) が、進みきるのを待つ。時計は使わない: アプリ役は、どれもすぐに答える。 */
export async function tick(hops = HOPS): Promise<void> {
  await Promise.resolve();
  if (hops > 0) await tick(hops - 1);
}

/** 依頼が通ったあとの表示: 保存は、未保存のしるしを消す。 */
const passed = (seen: View, request: Request): Outcome => ({
  ok: true,
  view: { ...seen, dirty: request.op === "save" ? false : seen.dirty },
});

const NOTHING: Tally = { done: 0, refused: 0, unknown: 0, unsent: 0 };

/** アプリ役・列・時計を、テストが決める。`app.answering` が false なら、読み取りに答えない。 */
export function closeScene(current: View) {
  const app: { view: View | null; answering: boolean; reads: number } = { view: current, answering: true, reads: 0 };
  const pending: Pending = { unanswered: 0, queued: 0 };
  /** `settle` は、列が空になったことにする (待ちはじめてから終わった依頼の数を渡す)。 */
  const waiting: ((tally: Tally) => void)[] = [];
  const idle = {
    settle(tally: Partial<Tally>) {
      Object.assign(pending, { unanswered: 0, queued: 0 });
      for (const resolve of waiting.splice(0)) resolve({ ...NOTHING, ...tally });
    },
  };
  const timers: { ms: number; run: () => void; cancelled: boolean }[] = [];
  const states: CloseState[] = [];
  const sent: Request[] = [];
  const gate: { open: Promise<void> } = { open: Promise.resolve() };
  /** 依頼への答え。決めていなければ、通る (保存は、未保存のしるしを消す)。 */
  const answers: Outcome[] = [];
  const saveRequest = vi.fn<(seen: View) => Promise<DocumentRequest | null>>((seen) =>
    Promise.resolve({ op: "save", path: null, expected_document: seen.document, expected_revision: seen.revision }),
  );
  /** 保存の競合を選んでもらった結果 (保存できたら、そのあとの表示)。決めていなければ、保存しなかった。 */
  const resolveConflict = vi.fn<(seen: View, delivery: Delivery) => Promise<View | null>>(() => Promise.resolve(null));
  const takeOver = vi.fn<() => void>();
  /** 録っている演奏を終えて並べた結果。決めていなければ、録っていない。 */
  const lay = vi.fn<(seen: View) => Promise<Laid>>((seen) => Promise.resolve({ view: seen, problem: null }));
  const closer = createCloser({
    lay,
    resolve: resolveConflict,
    takeOver,
    pending: () => pending,
    idle: () =>
      pending.unanswered + pending.queued === 0
        ? Promise.resolve({ ...NOTHING })
        : new Promise((resolve) => {
            waiting.push(resolve);
          }),
    after: (ms, run) => {
      const timer = { ms, run, cancelled: false };
      timers.push(timer);
      return () => {
        timer.cancelled = true;
      };
    },
    read: () => {
      app.reads += 1;
      return app.answering ? Promise.resolve(app.view) : new Promise(() => {});
    },
    send: (seen, request): Promise<Delivery> => {
      if (request === null) return Promise.resolve({ sent: false });
      sent.push(request);
      const outcome = answers.shift() ?? passed(seen, request);
      app.view = outcome.ok ? outcome.view : app.view;
      return gate.open.then(() => ({ sent: true, request, outcome, dropped: 0 }));
    },
    saveRequest,
    show: (state) => {
      states.push(state);
    },
  });
  /** これからの依頼への答えを止める。戻り値を呼ぶと、届く。 */
  const holdAnswers = () => {
    const opened: (() => void)[] = [];
    gate.open = new Promise((resolve) => {
      opened.push(resolve);
    });
    return () => {
      for (const open of opened) open();
    };
  };
  /** `ms` ミリ秒の時計のうち、まだ動いているものを鳴らす。 */
  const ring = (ms: number) => {
    for (const timer of timers.filter((candidate) => candidate.ms === ms && !candidate.cancelled)) {
      timer.cancelled = true;
      timer.run();
    }
  };
  return {
    lay,
    ring,
    holdAnswers,
    app,
    pending,
    idle,
    timers,
    states,
    sent,
    answers,
    saveRequest,
    resolveConflict,
    takeOver,
    closer,
    last: () => states.at(-1),
  };
}
