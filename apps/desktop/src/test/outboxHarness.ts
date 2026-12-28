// 依頼の列 (src/logic/outbox.ts) のテストが使う、アプリ役と時計。
import { expect, vi } from "vitest";
import type { Courier } from "../logic/courier";
import { createOutbox } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { Request } from "../types";

/** 答えを、テストが決めた時に 1 つずつ返すアプリと、テストが進める時計。 */
export function outboxApp(withClip: Courier["withClip"] = (view) => Promise.resolve(view)) {
  const answers: ((outcome: Outcome) => void)[] = [];
  const execute = vi.fn<(request: Request) => Promise<Outcome>>(
    () =>
      new Promise((resolve) => {
        answers.push(resolve);
      }),
  );
  const timers: { due: number; run: () => void }[] = [];
  let now = 0;
  /** 約束を列から除く。まだ列にあったか (果たされても、取り消されてもいなかったか) を返す。 */
  const forget = (timer: { due: number; run: () => void }) => {
    const index = timers.indexOf(timer);
    if (index !== -1) timers.splice(index, 1);
    return index !== -1;
  };
  const after = (ms: number, run: () => void) => {
    const timer = { due: now + ms, run };
    timers.push(timer);
    return () => {
      forget(timer);
    };
  };
  /** 時計を `ms` 進め、その間に来る約束を、時刻の順に果たす。 */
  const advance = (ms: number) => {
    now += ms;
    // 列は、約束した順 (待ちの知らせは、待つのをやめるより先に約束される)。果たす途中で取り消されたものは、果たさない。
    for (const timer of timers.filter((candidate) => candidate.due <= now)) {
      if (forget(timer)) timer.run();
    }
  };
  const waiting = vi.fn<(request: Request) => void>();
  const answer = async (outcome: Outcome) => {
    await vi.waitFor(() => {
      expect(answers.length).toBeGreaterThan(0);
    });
    answers.shift()?.(outcome);
  };
  const expectations = () =>
    execute.mock.calls.map(([request]) => ("expected_revision" in request ? request.expected_revision : null));
  const outbox = createOutbox({ withClip, execute, after, waiting });
  return { outbox, execute, answer, expectations, advance, waiting, pending: () => timers.length };
}
