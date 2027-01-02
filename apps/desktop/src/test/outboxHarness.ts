// 依頼の列 (src/logic/outbox.ts) のテストが使う、アプリ役と時計。
import { expect, vi } from "vitest";
import type { Courier } from "../logic/courier";
import { createOutbox } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import { believedOf, commandsRequest } from "../logic/request";
import type { Request, View } from "../types";
import { view } from "./fixtures";
import { tempoAtStart } from "../logic/timed";

export const DOC = "00000000000000a1.0";
export const NEXT_DOC = "00000000000000a1.1";
/** revision `revision` の表示。通し番号は、言わなければ revision と同じ (編集のたびに 1 つ進む)。 */
export const at = (revision: number, overrides: Partial<View> = {}): View =>
  view({ document: DOC, revision, sequence: String(revision), ...overrides });
export const ok = (revision: number, overrides: Partial<View> = {}): Outcome => ({
  ok: true,
  view: at(revision, overrides),
});
export const refused = (kind: "stale" | "rejected"): Outcome => ({ ok: false, refusal: { kind, message: kind } });
export const undo = (base: View) => commandsRequest([{ type: "undo" }], believedOf(base));
/** いまのテンポから 1 上げる (相対的な操作)。 */
export const faster = (base: View) =>
  commandsRequest([{ type: "tempo_set", bpm: tempoAtStart(base.project) + 1 }], believedOf(base));
export const tempo = (bpm: number) => ({ project: { ...view().project, tempo: bpm } });

/** 答えを、テストが決めた時に 1 つずつ返すアプリと、テストが進める時計。 */
export function outboxApp(withClip: Courier["withClip"] = (base) => Promise.resolve(base)) {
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
  const same = (base: View) => Promise.resolve(base);
  const outbox = createOutbox({ withClip, withLine: same, withLists: same, execute, after, waiting });
  return { outbox, execute, answer, expectations, advance, waiting, pending: () => timers.length };
}
