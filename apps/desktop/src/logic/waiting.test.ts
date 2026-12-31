import { expect, test, vi } from "vitest";
import { at, refused } from "../test/outboxHarness";
import { createLedger, dependents, doomedBy, isRequest, OUTSIDE, pendingOf, unmade, type Entry } from "./waiting";

const entry = (over: Partial<Entry> = {}): Entry => ({
  ...OUTSIDE,
  next: () => null,
  voice: () => null,
  settle: vi.fn<Entry["settle"]>(),
  ...over,
});

test("what waits and what is unanswered are counted apart, without what another operation counts", () => {
  const own = entry();
  expect(pendingOf([own, entry({ counted: false })], [own, own])).toEqual({ unanswered: 1, queued: 2 });
});

test("only a request is sent; the rest says why", () => {
  expect(isRequest({ op: "show" })).toBe(true);
  expect([null, "nothing" as const, { refused: "x" }].map((built) => isRequest(built))).toEqual([false, false, false]);
  expect(unmade(entry(), null)).toEqual({ sent: false });
  expect(unmade(entry({ chain: { base: at(1), alone: false } }), null)).toEqual({ sent: false, why: "gone" });
});

test("a refusal that reloads takes everything along; another one only what was built on it", () => {
  const queue = [entry({ what: { same: "a", touches: ["a"] } }), entry()];
  const own = entry({ what: { same: "b", touches: ["a"] } });
  expect(doomedBy(queue, own, refused("stale"))).toEqual(queue);
  expect(doomedBy(queue, own, refused("rejected"))).toEqual(queue.slice(0, 1));
  expect(dependents(["b"], [{ touches: ["a"] }])).toEqual([]);
});

test("a dropped request ends unsent, and is counted for who waits", async () => {
  const [stays, goes] = [entry(), entry()];
  const queue = [stays, goes];
  const ledger = createLedger(queue);
  const idle = ledger.idle();
  expect(ledger.drop([goes])).toBe(1);
  expect(queue).toEqual([stays]);
  expect(goes.settle).toHaveBeenCalledWith({ sent: false });
  ledger.emptied();
  expect(await idle).toEqual({ done: 0, refused: 0, unknown: 0, unsent: 1 });
});
