import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import { ANSWER_TIMEOUT_MS, attempt, filled, WAITING_NOTICE_MS, type Courier } from "./courier";
import type { Outcome } from "./refusal";
import { SHOW } from "./request";

const DONE: Outcome = { ok: true, view: view() };
const never = <T>() => new Promise<T>(() => {});

/** 約束した時を、テストが選んで来させる。 */
function desk(change: Partial<Courier> = {}) {
  const timers = new Map<number, () => void>();
  const courier: Courier = {
    execute: () => never(),
    withClip: () => never(),
    withLine: () => never(),
    withLists: () => never(),
    after: (ms, run) => {
      timers.set(ms, run);
      return () => {
        timers.delete(ms);
      };
    },
    waiting: vi.fn<Courier["waiting"]>(),
    ...change,
  };
  return { courier, timers, pass: (ms: number) => timers.get(ms)?.() };
}

test("an answer ends the waiting, and leaves no timer behind", async () => {
  const { courier, timers } = desk({ execute: () => Promise.resolve(DONE) });
  await expect(attempt(courier, SHOW)).resolves.toBe(DONE);
  expect(timers.size).toBe(0);
  expect(courier.waiting).not.toHaveBeenCalled();
});

test.each([
  { quiet: false, told: 1 },
  { quiet: true, told: 0 },
])("a slow answer (quiet: $quiet) is told $told times, and is given up in the end", async ({ quiet, told }) => {
  const { courier, timers, pass } = desk();
  const outcome = attempt(courier, SHOW, quiet);
  pass(WAITING_NOTICE_MS);
  expect(courier.waiting).toHaveBeenCalledTimes(told);
  pass(ANSWER_TIMEOUT_MS);
  await expect(outcome).resolves.toMatchObject({ ok: false, refusal: { kind: "outcome_unknown" } });
  expect(timers.size).toBe(0);
});

test("a call that fails is an outcome that nobody knows", async () => {
  const { courier } = desk({ execute: () => Promise.reject(new Error("gone")) });
  await expect(attempt(courier, SHOW)).resolves.toEqual({
    ok: false,
    refusal: { kind: "outcome_unknown", message: "gone" },
  });
});

test("a base is filled with the clip, or known to be without it when that takes too long", async () => {
  const base = view();
  const full = view({ revision: 1 });
  const quick = desk({ withClip: () => Promise.resolve(full) });
  await expect(filled(quick.courier, () => quick.courier.withClip(base, 50))).resolves.toBe(full);
  expect(quick.timers.size).toBe(0);
  const slow = desk();
  const going = filled(slow.courier, () => slow.courier.withClip(base, 50));
  slow.pass(ANSWER_TIMEOUT_MS);
  await expect(going).resolves.toBeNull();
});
