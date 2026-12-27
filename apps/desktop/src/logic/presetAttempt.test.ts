import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import type { View } from "../types";
import type { Delivery } from "./outbox";
import { attempt, type Attempting } from "./presetAttempt";
import { deleteRequest } from "./presets";
import { READ_WAIT_MS, type Outcome } from "./refusal";

const NOW = view({ revision: 4 });
const build = (now: View) => deleteRequest({ name: "A", seen: "a1" }, now);
const answered = (outcome: Outcome): Delivery => ({ sent: true, request: build(NOW), outcome, dropped: 0 });

/** 外の役。`read` と `sendFile` の答えは、テストが決める。 */
function outside(read: () => Promise<View | null>, delivery: Delivery = answered({ ok: true, view: NOW })) {
  const timers: { ms: number; run: () => void }[] = [];
  const failed = vi.fn<(error: string) => void>();
  const sendFile = vi.fn<Attempting["sendFile"]>(() => Promise.resolve(delivery));
  const after = (ms: number, run: () => void) => {
    timers.push({ ms, run });
    return () => {};
  };
  return { deps: { read, sendFile, failed, after }, timers };
}
const here = () => Promise.resolve(NOW);

test("what is sent is made from the state right before it, and is not counted twice", async () => {
  const { deps } = outside(here);
  expect(await attempt(deps, view(), build)).toEqual({ fate: "done", now: NOW, view: NOW });
  expect(deps.sendFile).toHaveBeenCalledWith(NOW, expect.objectContaining({ expected_revision: 4 }), false);
});

test("a check without an answer ends in time and sends nothing", async () => {
  const { deps, timers } = outside(() => new Promise(() => {}));
  const done = attempt(deps, view(), build);
  expect(timers.map(({ ms }) => ms)).toEqual([READ_WAIT_MS]);
  timers[0]?.run();
  expect(await done).toMatchObject({ fate: "unsent", sent: false });
  expect(deps.sendFile).not.toHaveBeenCalled();
  expect(deps.failed.mock.lastCall?.[0]).toContain("答えがありません");
});

test.each([
  ["the state cannot be read", () => Promise.resolve(null), build],
  ["there is a reason not to", here, () => "no place"],
  ["it is another document", () => Promise.resolve(view({ document: "00000000000000a1.1" })), build],
])("nothing is sent when %s, and the reason is said below", async (_, read, make) => {
  const { deps } = outside(read);
  expect(await attempt(deps, view(), make)).toMatchObject({ fate: "unsent", sent: false });
  expect(deps.sendFile).not.toHaveBeenCalled();
  expect(deps.failed).toHaveBeenCalledOnce();
});

test.each<[string, Delivery, object]>([
  [
    "refused",
    answered({ ok: false, refusal: { kind: "rejected", message: "taken" } }),
    { fate: "refused", why: "taken", sent: true },
  ],
  [
    "without an answer",
    answered({ ok: false, refusal: { kind: "outcome_unknown", message: "?" } }),
    { fate: "unknown", sent: true },
  ],
  ["dropped", { sent: false }, { fate: "unsent", sent: false }],
])("a request that was %s is told apart", async (_, delivery, wanted) => {
  const { deps } = outside(here, delivery);
  expect(await attempt(deps, view(), build)).toMatchObject(wanted);
});
