import { expect, test, vi } from "vitest";
import { tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import { READ_WAIT_MS } from "./refusal";
import { createSteps, readNow } from "./steps";

test("starting again or cancelling ends the step that was waiting", async () => {
  const steps = createSteps();
  const failed = vi.fn<(reason: string) => void>();
  const alive: (() => boolean)[] = [];
  const wait = (living: () => boolean) => {
    alive.push(living);
    return Promise.resolve();
  };
  steps.start(wait, failed);
  expect(alive.map((living) => living())).toEqual([true]);
  steps.start(wait, failed);
  expect(alive.map((living) => living())).toEqual([false, true]);
  steps.cancel();
  await tick();
  expect(alive.map((living) => living())).toEqual([false, false]);
  expect(failed).not.toHaveBeenCalled();
});

test("a step that throws reports the reason, unless it was already over", async () => {
  const steps = createSteps();
  const failed = vi.fn<(reason: string) => void>();
  steps.start(() => Promise.reject(new Error("no dialog")), failed);
  await tick();
  expect(failed).toHaveBeenCalledExactlyOnceWith("no dialog");
  steps.start(() => Promise.reject(new Error("late")), failed);
  steps.cancel();
  await tick();
  expect(failed).toHaveBeenCalledOnce();
});

test("reading gives up after the deadline", async () => {
  const timers: { ms: number; run: () => void }[] = [];
  const after = (ms: number, run: () => void) => {
    timers.push({ ms, run });
    return () => {};
  };
  await expect(readNow({ after, read: () => Promise.resolve(view()) })).resolves.toEqual(view());
  const silent = readNow({ after, read: () => new Promise(() => {}) });
  expect(timers.at(-1)?.ms).toBe(READ_WAIT_MS);
  timers.at(-1)?.run();
  await expect(silent).resolves.toBeNull();
});
