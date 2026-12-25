// 窓を閉じる手順 (src/logic/close.ts) のテストが使う、アプリ役・依頼の列・時計。どれも、テストが決める。
import { vi } from "vitest";
import { createCloser, type CloseState } from "../logic/close";
import type { Delivery, Pending, Tally } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { Request, View } from "../types";

export const refused = (kind: "stale" | "unsaved" | "rejected", message: string): Outcome => ({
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

/** アプリ役・列・時計を、テストが決める。 */
export function closeScene(current: View) {
  const app: { view: View | null } = { view: current };
  const pending: Pending = { unanswered: 0, queued: 0 };
  const idle: { settle: (tally: Tally) => void } = { settle: () => {} };
  const timers: { ms: number; run: () => void; cancelled: boolean }[] = [];
  const states: CloseState[] = [];
  const sent: Request[] = [];
  /** 依頼への答え。決めていなければ、通る (保存は、未保存のしるしを消す)。 */
  const answers: Outcome[] = [];
  const saveRequest = vi.fn<(seen: View) => Promise<Request | null>>((seen) =>
    Promise.resolve({ op: "save", path: null, expected_document: seen.document, expected_revision: seen.revision }),
  );
  const closer = createCloser({
    pending: () => pending,
    idle: () =>
      new Promise((resolve) => {
        idle.settle = resolve;
      }),
    after: (ms, run) => {
      const timer = { ms, run, cancelled: false };
      timers.push(timer);
      return () => {
        timer.cancelled = true;
      };
    },
    read: () => Promise.resolve(app.view),
    send: (seen, request): Promise<Delivery> => {
      sent.push(request);
      const outcome = answers.shift() ?? passed(seen, request);
      app.view = outcome.ok ? outcome.view : app.view;
      return Promise.resolve({ sent: true, request, outcome, dropped: 0 });
    },
    saveRequest,
    show: (state) => {
      states.push(state);
    },
  });
  return { app, pending, idle, timers, states, sent, answers, saveRequest, closer, last: () => states.at(-1) };
}
