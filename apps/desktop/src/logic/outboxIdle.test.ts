// 依頼の列 (src/logic/outbox.ts) が、いま何を抱えているか・いつ空になったかを答えること (窓を閉じる手順が使う)。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { outboxApp as app } from "../test/outboxHarness";
import type { View } from "../types";
import type { Outcome } from "./refusal";
import { believedOf, commandsRequest } from "./request";

const at = (revision: number): View => view({ revision, sequence: String(revision) });
const ok = (revision: number): Outcome => ({ ok: true, view: at(revision) });
const refused = (kind: "stale" | "rejected"): Outcome => ({ ok: false, refusal: { kind, message: kind } });
const undo = (base: View) => commandsRequest([{ type: "undo" }], believedOf(base));

test("the outbox says how many requests are unanswered and how many are queued", async () => {
  const { outbox, answer } = app();
  expect(outbox.pending()).toEqual({ unanswered: 0, queued: 0 });
  const first = outbox.send(at(1), undo);
  const second = outbox.send(at(1), undo);
  const third = outbox.aside(() => ({ op: "audio_restart" }));
  expect(outbox.pending()).toEqual({ unanswered: 1, queued: 2 });
  await answer(ok(2));
  await first;
  expect(outbox.pending()).toEqual({ unanswered: 1, queued: 1 });
  await answer(ok(3));
  await answer(ok(3));
  await Promise.all([second, third]);
  expect(outbox.pending()).toEqual({ unanswered: 0, queued: 0 });
});

test("an idle outbox is idle at once; a busy one tells when it emptied and what became of each request", async () => {
  const { outbox, answer } = app();
  await expect(outbox.idle()).resolves.toEqual({ done: 0, refused: 0, unknown: 0, unsent: 0 });

  const sent = [outbox.send(at(1), undo), outbox.send(at(1), undo), outbox.send(at(1), undo)];
  let settled: unknown = null;
  const idle = outbox.idle().then((tally) => {
    settled = tally;
    return tally;
  });
  await answer(ok(2));
  await sent[0];
  expect(settled).toBeNull();
  // 2 つめが読み直しになって、3 つめは送られない。どちらも、数に入る (黙って消えない)。
  await answer(refused("stale"));
  await expect(idle).resolves.toEqual({ done: 1, refused: 1, unknown: 0, unsent: 1 });
  await expect(sent[2]).resolves.toEqual({ sent: false });
});

test("a request with no answer is counted apart from the refused ones once the outbox stops waiting for it", async () => {
  const { outbox, advance } = app();
  void outbox.send(at(1), undo);
  const idle = outbox.idle();
  advance(10_000);
  await expect(idle).resolves.toEqual({ done: 0, refused: 0, unknown: 1, unsent: 0 });
});

test("a request made while the outbox is being watched is counted too", async () => {
  const { outbox, answer } = app();
  const first = outbox.send(at(1), undo);
  const idle = outbox.idle();
  const second = outbox.send(at(1), () => null);
  await answer(ok(2));
  await Promise.all([first, second]);
  await expect(idle).resolves.toEqual({ done: 1, refused: 0, unknown: 0, unsent: 1 });
});

test("a request that had nothing to do is not counted as lost", async () => {
  const { outbox, answer } = app();
  void outbox.send(at(1), undo);
  const idle = outbox.idle();
  const nothing = outbox.send(at(1), () => "nothing");
  const impossible = outbox.send(at(1), () => ({ refused: "できません" }));
  await answer(ok(2));
  await expect(nothing).resolves.toEqual({ sent: false });
  await expect(impossible).resolves.toEqual({ sent: false, why: { refused: "できません" } });
  await expect(idle).resolves.toEqual({ done: 1, refused: 0, unknown: 0, unsent: 0 });
});
