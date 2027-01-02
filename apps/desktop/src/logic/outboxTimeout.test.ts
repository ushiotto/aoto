// 依頼の列: 答えが返らない・届かない依頼。
import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import { outboxApp as app } from "../test/outboxHarness";
import type { View } from "../types";
import { ANSWER_TIMEOUT_MS, WAITING_NOTICE_MS } from "./courier";
import { PATIENCE_MS } from "./hurry";
import { nameOf, press, settle } from "../test/stopRandom";
import type { Outcome } from "./refusal";
import { believedOf, commandsRequest } from "./request";
import { tempoAtStart } from "./timed";

const at = (revision: number): View => view({ revision, sequence: String(revision) });
const ok = (revision: number): Outcome => ({ ok: true, view: at(revision) });
const undo = (base: View) => commandsRequest([{ type: "undo" }], believedOf(base));
const faster = (base: View) =>
  commandsRequest([{ type: "tempo_set", bpm: tempoAtStart(base.project) + 1 }], believedOf(base));

// レビュー (#86): 答えが返らない依頼は、何も出さずに、うしろの操作を永久に止めていた。
test("a request that never answers is announced, then given up as unknown without being sent again", async () => {
  const { outbox, execute, advance, waiting } = app();
  const stuck = outbox.send(at(4), faster);
  const behind = outbox.send(at(4), undo);
  await vi.waitFor(() => {
    expect(execute).toHaveBeenCalledTimes(1);
  });
  advance(WAITING_NOTICE_MS - 1);
  expect(waiting).not.toHaveBeenCalled();
  advance(1);
  expect(waiting).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ command: { type: "tempo_set", bpm: 121 } }),
  );

  advance(ANSWER_TIMEOUT_MS - WAITING_NOTICE_MS);
  await expect(stuck).resolves.toMatchObject({
    sent: true,
    outcome: { ok: false, refusal: { kind: "outcome_unknown" } },
    dropped: 1,
  });
  await expect(behind).resolves.toEqual({ sent: false });
  // 送り直していない。うしろの操作も送っていない。
  expect(execute).toHaveBeenCalledTimes(1);
});

test("an answer in time cancels the notice and the timeout", async () => {
  const { outbox, answer, advance, waiting, pending } = app();
  const sent = outbox.send(at(4), undo);
  await answer(ok(5));
  await expect(sent).resolves.toMatchObject({ outcome: { ok: true } });
  expect(pending()).toBe(0);
  advance(ANSWER_TIMEOUT_MS);
  expect(waiting).not.toHaveBeenCalled();
});

test("a request that could not be delivered is unknown too: the queue goes on after a reload, not before", async () => {
  const { outbox, execute, answer, pending } = app();
  execute.mockRejectedValueOnce(new Error("the window lost the app"));
  const broken = outbox.send(at(4), undo);
  const behind = outbox.send(at(4), undo);
  await expect(broken).resolves.toMatchObject({
    outcome: { ok: false, refusal: { kind: "outcome_unknown", message: "the window lost the app" } },
    dropped: 1,
  });
  await expect(behind).resolves.toEqual({ sent: false });
  expect(pending()).toBe(0);
  const later = outbox.send(at(9), undo);
  await answer(ok(10));
  await expect(later).resolves.toMatchObject({ sent: true });
});

test("what the screen reads by itself is waited for without a notice, and given up like the others", async () => {
  const { outbox, execute, advance, waiting } = app();
  const read = outbox.aside(() => ({ op: "sound_search" }), true);
  await vi.waitFor(() => {
    expect(execute).toHaveBeenCalledTimes(1);
  });
  advance(ANSWER_TIMEOUT_MS);
  await expect(read).resolves.toMatchObject({ outcome: { refusal: { kind: "outcome_unknown" } } });
  expect(waiting).not.toHaveBeenCalled();
});

// アプリは、あとから送った同じ設定が届くと、前のものをまるごと断る。だから、ふつうに答えが返るあいだ、2 つを同時に送らない。
test("a setting is never sent while another one is unanswered, also when a stop goes past", async () => {
  const bench = app();
  const level = bench.outbox.aside(() => ({ op: "sound_play_set", level_db: -6 }));
  const beat = bench.outbox.aside(() => ({ op: "sound_play_set", follow_tempo: true }));
  void press(bench, { type: "transport_stop" });
  await settle();
  bench.advance(PATIENCE_MS);
  expect(bench.execute.mock.calls.map(([request]) => nameOf(request))).toEqual(["sound_play_set", "transport_stop"]);
  await bench.answer(ok(1));
  await settle();
  expect(await level).toMatchObject({ outcome: { ok: true } });
  expect(bench.execute).toHaveBeenCalledTimes(2);
  await bench.answer(ok(1));
  await bench.answer(ok(1));
  expect(await beat).toMatchObject({ outcome: { ok: true } });
  expect(bench.execute.mock.calls.map(([request]) => nameOf(request))).toEqual([
    "sound_play_set",
    "transport_stop",
    "sound_play_set",
  ]);
});
