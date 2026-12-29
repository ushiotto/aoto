import { expect, test, vi } from "vitest";
import { tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import type { View } from "../types";
import { createOpenPart, readAgainMs, READ_TIMEOUT_MS, type Kind, type Part } from "./openPart";
import type { Outcome } from "./refusal";

/** 試しの中身: 保存先。`revision` が同じなら、同じ中身。 */
const PATH: Kind<{ document: string; changed_at: number; path: string }> = {
  keyOf: () => "path",
  contentIn: ({ document, revision, path }) => (path === null ? null : { document, changed_at: revision, path }),
  withContent: (own, held) => (held?.changed_at === own.revision ? { ...own, path: held.path } : own),
};
const at = (revision: number, path: string | null = null): View => view({ revision, sequence: String(revision), path });

function owned(answer: Promise<Outcome>) {
  const read = vi.fn<Part["read"]>().mockReturnValue(answer);
  const opened = vi.fn<(own: View) => void>();
  const unread = vi.fn<(why: string | null) => void>();
  const timers: { ms: number; run: () => void }[] = [];
  const after = (ms: number, run: () => void) => {
    const timer = { ms, run };
    timers.push(timer);
    return () => {
      if (timers.includes(timer)) timers.splice(timers.indexOf(timer), 1);
    };
  };
  const pass = () => {
    const due = timers.shift();
    due?.run();
    return due?.ms;
  };
  const part: Part = { key: "path", changedAt: ({ revision }) => revision, read };
  return { read, opened, unread, timers, pass, part, owner: createOpenPart(PATH, { after, opened, unread }) };
}
const REFUSED: Outcome = { ok: false, refusal: { kind: "rejected", message: "no" } };

test("a read without an answer is asked again, and nothing is asked any more when the part is left", async () => {
  const { read, unread, owner, part, pass, timers } = owned(new Promise(() => {}));
  owner.want(at(3), part);
  expect(pass()).toBe(READ_TIMEOUT_MS);
  expect(unread).toHaveBeenLastCalledWith("答えがありません");
  expect(pass()).toBe(readAgainMs(0));
  expect(read).toHaveBeenCalledTimes(2);
  read.mockResolvedValue(REFUSED);
  owner.want(at(4), part);
  await tick();
  owner.want(at(4), null);
  expect(timers).toEqual([]);
  expect(unread).toHaveBeenLastCalledWith(null);
});

test("an answer older than the screen is not shown as if it were of now, and is asked for again", async () => {
  const { opened, unread, owner, part, timers } = owned(Promise.resolve({ ok: true, view: at(2, "old") }));
  owner.want(at(3), part);
  await tick();
  expect(owner.seen(at(3)).path).toBeNull();
  expect(unread).toHaveBeenLastCalledWith("答えが、いまの表示より古いものでした");
  expect(timers.map(({ ms }) => ms)).toEqual([readAgainMs(0)]);
  expect(opened.mock.calls.map(([own]) => own.revision)).toEqual([2]);
});

test("the pause between the reads doubles up to half a minute", () => {
  expect([0, 1, 4, 5, 50].map((tries) => readAgainMs(tries))).toEqual([1000, 2000, 16_000, 30_000, 30_000]);
});
