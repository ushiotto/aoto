import { expect, test } from "vitest";
import { unreadIn } from "./recoveryUnread";
import type { Outcome } from "./refusal";

const answered = (outcome: Outcome) => unreadIn({ sent: true, request: { op: "show" }, outcome, dropped: 0 });

test("a file that does not match and one that cannot be read offer the way on, other refusals do not", () => {
  const why = { name: "project_not_read", of: { path: "/song.aoto", why: "not_answering" } } as const;
  expect(answered({ ok: false, refusal: { kind: "conflict", message: "why" } })).toBeNull();
  expect(answered({ ok: false, refusal: { kind: "rejected", message: "why", app: why } })).toBe("not_answering");
  expect(answered({ ok: false, refusal: { kind: "rejected", message: "why" } })).toBeUndefined();
});
