// つまみを動かしているあいだの値の置き換え (Outbox.replace): 送るのは最新の値だけ。ほかの依頼は、決して追い越さない。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { outboxApp as app } from "../test/outboxHarness";
import type { View } from "../types";
import { believedOf, commandsRequest } from "./request";
import type { Outcome } from "./refusal";

const at = (revision: number, overrides: Partial<View> = {}): View =>
  view({ revision, sequence: String(revision), ...overrides });
const ok = (revision: number, overrides: Partial<View> = {}): Outcome => ({ ok: true, view: at(revision, overrides) });
const SAVE = { op: "save", path: null } as const;

function stage() {
  const role = app();
  const { outbox, execute } = role;
  /** つまみ `same` を `bpm` にする。 */
  const turn = (bpm: number, same = "g:1", seen = at(1)) =>
    outbox.replace(seen, { same, touches: [same] }, (base) =>
      commandsRequest([{ type: "tempo_set", bpm }], believedOf(base), same),
    );
  /** アプリに届いたもの。値の書き換えは値、ほかは名前。 */
  const received = () =>
    execute.mock.calls.map(([request]) => {
      if (request.op !== "dispatch") return request.op;
      return request.command.type === "tempo_set" ? request.command.bpm : request.command.type;
    });
  return { ...role, turn, received };
}

test("while an answer is pending only the newest value waits", async () => {
  const { turn, answer, received, expectations, outbox } = stage();
  const all = [121, 122, 123, 124].map((bpm) => turn(bpm));
  expect(outbox.pending()).toEqual({ unanswered: 1, queued: 1 });
  await answer(ok(2));
  await answer(ok(3));
  const deliveries = await Promise.all(all);
  expect(received()).toEqual([121, 124]);
  expect(expectations()).toEqual([1, 2]);
  expect(deliveries.map((delivery) => delivery.sent)).toEqual([true, false, false, true]);
});

test("a value never replaces one from before a save, a stop, an undo or any other request", async () => {
  const { turn, answer, received, outbox } = stage();
  void turn(121);
  void turn(122);
  void outbox.send(at(1), () => SAVE, true);
  void turn(123);
  void outbox.send(at(1), (base) => commandsRequest([{ type: "transport_stop" }], believedOf(base)));
  void turn(124);
  void outbox.aside(() => ({ op: "audio_restart" }));
  void turn(125);
  void turn(126);
  void outbox.send(at(1), (base) => commandsRequest([{ type: "undo" }], believedOf(base)));
  const last = turn(127);
  for (let revision = 2; revision <= 11; revision += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 答えは 1 つずつ返す
    await answer(ok(revision));
  }
  await last;
  expect(received()).toEqual([121, 122, "save", 123, "transport_stop", 124, "audio_restart", 126, "undo", 127]);
});

test("another dial, and another drag of the same dial, are not replaced", async () => {
  const { turn, answer, received } = stage();
  const all = [turn(121, "a"), turn(122, "a"), turn(123, "b"), turn(124, "a"), turn(125, "a2")];
  for (let revision = 2; revision <= 6; revision += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 答えは 1 つずつ返す
    await answer(ok(revision));
  }
  await Promise.all(all);
  expect(received()).toEqual([121, 122, 123, 124, 125]);
});

test("a replaced value is not a lost operation: closing the window does not count it", async () => {
  const { turn, answer, outbox } = stage();
  void turn(121);
  void turn(122);
  const idle = outbox.idle();
  void turn(123);
  await answer(ok(2));
  await answer(ok(3));
  expect(await idle).toEqual({ done: 2, refused: 0, unknown: 0, unsent: 0 });
});

test("after a refusal, values that started from it are dropped before anything else is sent, and others stay", async () => {
  const { answer, outbox, received, expectations } = stage();
  const set = (bpm: number, ...touches: string[]) =>
    outbox.replace(at(1), { same: `${bpm}`, touches }, (base) =>
      commandsRequest([{ type: "tempo_set", bpm }], believedOf(base)),
    );
  const first = set(121, "a");
  // a から始めた (a, b)、その b から始めた b。c は、別のもの。
  const based = [set(122, "a", "b"), set(123, "b")];
  const other = set(124, "c");
  const save = outbox.send(at(1), () => SAVE, true);
  await answer({ ok: false, refusal: { kind: "rejected", message: "no" } });
  expect(await first).toMatchObject({ dropped: 2 });
  expect(await Promise.all(based)).toEqual([{ sent: false }, { sent: false }]);
  await answer(ok(2));
  await answer(ok(2));
  await Promise.all([other, save]);
  expect(received()).toEqual([121, 124, "save"]);
  expect(expectations()).toEqual([1, 1, null]);
});

test("a value waiting behind a refusal that reloads is not sent", async () => {
  const { turn, answer, received } = stage();
  void turn(121);
  const waiting = turn(122);
  await answer({ ok: false, refusal: { kind: "stale", message: "moved" } });
  expect(await waiting).toEqual({ sent: false });
  expect(received()).toEqual([121]);
});
