// 選んでもらう手順 (src/logic/conflict.ts、src/logic/recovery.ts) のテストが使うアプリ役。答えは、テストが決める。
import { vi } from "vitest";
import type { Delivery } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { FailureKind, FileIdentity, Request, View } from "../types";

export const refusedWith = (kind: FailureKind, found?: FileIdentity): Outcome => ({
  ok: false,
  refusal: { kind, message: "why", ...(found === undefined ? {} : { found }) },
});

/** 時計は、テストが鳴らすまで鳴らない。読むと `app.view` が返り、依頼には `answers` を順に答える (無ければ、通す)。 */
export function choiceScene<S>(current: View) {
  const app: { view: View | null; answering: boolean } = { view: current, answering: true };
  const sent: Request[] = [];
  const states: S[] = [];
  const answers: Outcome[] = [];
  const timers: (() => void)[] = [];
  const pick = vi.fn<(current: string | null) => Promise<string | null>>(() => Promise.resolve(null));
  const gate: { open: Promise<void> } = { open: Promise.resolve() };
  return {
    app,
    sent,
    states,
    answers,
    timers,
    pick,
    last: () => states.at(-1),
    /** これからの依頼への答えを止める。戻り値を呼ぶと、届く。 */
    hold() {
      const opened: (() => void)[] = [];
      gate.open = new Promise((resolve) => {
        opened.push(resolve);
      });
      return () => {
        for (const open of opened) open();
      };
    },
    deps: {
      after: (_ms: number, run: () => void) => {
        timers.push(run);
        return () => {};
      },
      read: (): Promise<View | null> => (app.answering ? Promise.resolve(app.view) : new Promise(() => {})),
      send: async (seen: View, request: Request | null): Promise<Delivery> => {
        if (request === null) return { sent: false };
        sent.push(request);
        const outcome = answers.shift() ?? { ok: true, view: seen };
        await gate.open;
        return { sent: true, request, outcome, dropped: 0 };
      },
      pick,
      show: (state: S) => {
        states.push(state);
      },
    },
  };
}
