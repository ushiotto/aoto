// 音を止める依頼は、前の依頼の答えが返らなくても届く (src/logic/hurry.ts)。
import { expect, test, vi } from "vitest";
import type { View } from "../types";
import { believedOf, commandsRequest, type AsideRequest } from "./request";
import { at, faster, ok, outboxApp, refused } from "../test/outboxHarness";
import { nameOf, playing, playStops, press, settle } from "../test/stopRandom";
import type { SentCommand } from "./action";
import { ANSWER_TIMEOUT_MS } from "./courier";
import { PATIENCE_MS } from "./hurry";
import { SOUND_STOP } from "./preview";

type App = ReturnType<typeof outboxApp>;

const edit = ({ outbox }: App) => outbox.send(playing(1), faster);
const STOP: SentCommand = { type: "transport_stop" };
const START: SentCommand = { type: "transport_start" };
const TOGGLE: SentCommand = { type: "transport_toggle" };
const SEEDS = Array.from({ length: 300 }, (_, seed) => seed + 1);

const sent = ({ execute }: App) => execute.mock.calls.map(([request]) => nameOf(request));
/** 答えの返らない編集が 1 つあって、うしろに `later` が並んでいる。 */
const stuck = async () => {
  const app = outboxApp();
  const first = edit(app);
  await settle();
  return { app, first };
};

test("stop goes past a request without an answer, without a premise, and the edits stay in the queue", async () => {
  const { app, first } = await stuck();
  const later = edit(app);
  const stop = press(app, STOP);
  app.advance(PATIENCE_MS - 1);
  expect(sent(app)).toEqual(["tempo_set"]);
  app.advance(1);
  expect(app.execute.mock.lastCall).toEqual([{ op: "dispatch", command: STOP }]);
  expect(app.outbox.pending()).toEqual({ unanswered: 2, queued: 1 });
  await app.answer(ok(2));
  expect(await first).toMatchObject({ sent: true, dropped: 0 });
  // 停止の答えが返るまで、次は送らない。
  await settle();
  expect(sent(app)).toEqual(["tempo_set", "transport_stop"]);
  await app.answer(ok(2, { sequence: "3" }));
  expect(await stop).toMatchObject({ sent: true, dropped: 0, hurried: true });
  await app.answer(ok(3, { sequence: "4" }));
  expect(await later).toMatchObject({ outcome: { ok: true } });
  // 残した編集の前提は、自分の前の編集のあと。
  expect(app.expectations()).toEqual([1, null, 2]);
  expect(app.pending()).toBe(0);
});

test("while the app answers, stop keeps its place", async () => {
  const { app } = await stuck();
  const launch = press(app, START);
  const stop = press(app, STOP);
  await app.answer(ok(2));
  await app.answer(ok(2, { sequence: "3" }));
  await launch;
  app.advance(PATIENCE_MS);
  await app.answer(ok(2, { sequence: "4" }));
  expect(await stop).not.toHaveProperty("hurried");
  expect(sent(app)).toEqual(["tempo_set", "transport_start", "transport_stop"]);
  expect(app.expectations()).toEqual([1, 2, null]);
  expect(app.pending()).toBe(0);
});

/** 鳴っているか `isPlaying` の画面で `command` を押したとき、送った依頼の前提。 */
const premiseOf = async (command: SentCommand, isPlaying: boolean) => {
  const app = outboxApp();
  const seen = isPlaying ? playing(1) : at(1);
  void app.outbox.send(seen, (base) => commandsRequest([command], believedOf(base)), false, true, command.type);
  await settle();
  return app.expectations();
};

test.each<[SentCommand, boolean, number | null]>([
  [STOP, true, null],
  [STOP, false, null],
  [TOGGLE, true, null],
  [TOGGLE, false, 1],
  [START, true, 1],
  [{ type: "undo" }, true, 1],
])("only what surely stops a sound goes without a premise: %o, playing %s", async (command, isPlaying, premise) => {
  expect(await premiseOf(command, isPlaying)).toEqual([premise]);
});

test("what was pressed after a stop does not take somebody else's edit for something that was seen", async () => {
  const app = outboxApp();
  void press(app, STOP);
  const later = edit(app);
  // 停止の答えに、CLI の編集 (2) が入っている。
  await app.answer(ok(2, { sequence: "2" }));
  await settle();
  expect(app.expectations()).toEqual([null, 1]);
  void app.answer(refused("stale"));
  expect(await later).toMatchObject({ sent: true, outcome: { ok: false } });
});

test("what was pressed after a stop goes on from its own last edit", async () => {
  const app = outboxApp();
  void edit(app);
  void press(app, STOP);
  void edit(app);
  await app.answer(ok(2));
  await app.answer(ok(2, { sequence: "3" }));
  await settle();
  expect(app.expectations()).toEqual([1, null, 2]);
});

test("what would start the sound again is dropped and counted; what was asked after the stop is not", async () => {
  const { app } = await stuck();
  const before = [press(app, START), press(app, { type: "scene_launch", scene: { id: 1 } })];
  const stop = press(app, STOP);
  const after = press(app, START);
  app.advance(PATIENCE_MS);
  expect(await Promise.all(before)).toEqual([{ sent: false }, { sent: false }]);
  await app.answer(ok(2));
  await app.answer(ok(2, { sequence: "3" }));
  expect(await stop).toMatchObject({ dropped: 2 });
  await app.answer(ok(2, { sequence: "4" }));
  expect(await after).toMatchObject({ sent: true });
  expect(sent(app)).toEqual(["tempo_set", "transport_stop", "transport_start"]);
});

test("space stops the song that was playing, and never starts one past the queue", async () => {
  const { app } = await stuck();
  void press(app, TOGGLE);
  // 続けて 2 度: 2 つめは、止まったあとに鳴らすもの。
  void press(app, TOGGLE);
  app.advance(PATIENCE_MS);
  expect(sent(app)).toEqual(["tempo_set", "transport_stop"]);
  const idle = await stuck();
  void press(idle.app, TOGGLE, playing(1, false));
  idle.app.advance(PATIENCE_MS);
  expect(sent(idle.app)).toEqual(["tempo_set"]);
});

test("the stop of a preview passes and leaves the song alone", async () => {
  const { app } = await stuck();
  const launch = press(app, START);
  const hear = app.outbox.aside(() => ({ op: "sound_play", path: "/a.wav", over: false }));
  void app.outbox.aside(() => SOUND_STOP);
  app.advance(PATIENCE_MS);
  expect(await hear).toEqual({ sent: false });
  expect(sent(app)).toEqual(["tempo_set", "sound_stop"]);
  await app.answer(ok(2));
  await app.answer(ok(2));
  await app.answer(ok(2, { sequence: "3" }));
  expect(await launch).toMatchObject({ sent: true });
});

test("a stop whose answer never comes drops nothing more, and the queue goes on", async () => {
  const { app, first } = await stuck();
  const stop = press(app, STOP);
  app.advance(PATIENCE_MS);
  const later = edit(app);
  await app.answer(ok(2));
  await first;
  app.advance(ANSWER_TIMEOUT_MS);
  expect(await stop).toMatchObject({ dropped: 0, outcome: { ok: false, refusal: { kind: "outcome_unknown" } } });
  const idle = app.outbox.idle();
  // 停止のおくれた答えは捨てられ、残した編集は送られる。
  await app.answer(ok(2));
  await app.answer(ok(3));
  expect(await later).toMatchObject({ outcome: { ok: true } });
  expect(await idle).toMatchObject({ done: 1 });
});

test("the older answer of an outside request does not replace the one a stop brought back", async () => {
  const app = outboxApp();
  const build = vi.fn<(answered: View | null) => AsideRequest>(() => ({ op: "meter_reset" }));
  void app.outbox.aside(() => ({ op: "audio_restart" }));
  const stop = app.outbox.aside(() => SOUND_STOP);
  app.advance(PATIENCE_MS);
  const slow = app.execute.mock.results.length;
  expect(slow).toBe(2);
  await app.answer(ok(1, { sequence: "1" }));
  await app.answer(ok(1, { sequence: "2" }));
  await stop;
  const last = app.outbox.aside(build);
  await app.answer(refused("rejected"));
  await last;
  expect(build.mock.lastCall?.[0]).toMatchObject({ sequence: "2" });
});

/**
 * どの順に押して、いつ答えが返っても・返らなくても・断られても: 押した停止は、どれも {@link PATIENCE_MS} のうちに送られる。止める前に
 * 押した起動が、停止のあとに送られることも、止めたあとに押した起動が、停止より先に送られることもない。列は空になり、時計は残らない。
 */
const checked = async (seed: number, rough: boolean) => {
  const { waits, revived, early, edits, left } = await playStops(seed, rough);
  expect(waits.filter((wait) => wait === null || wait > PATIENCE_MS)).toEqual([]);
  expect({ revived, early, left }).toEqual({ revived: [], early: [], left: { unanswered: 0, queued: 0, timers: 0 } });
  return edits;
};

test.each(SEEDS)("any order of presses and answers loses no edit (%i)", async (seed) => {
  const edits = await checked(seed, false);
  expect(edits.sent).toEqual(edits.pressed);
});

test.each(SEEDS)("every stop is sent, also when requests before it are given up or refused (%i)", async (seed) => {
  const { sent: own } = await checked(seed, true);
  expect(own).toEqual(own.toSorted((one, other) => one - other));
});

/** 諦めるのと同じときに、列にいる停止。待つ長さが、まだ残っている。 */
test.each([
  [
    "given up",
    ANSWER_TIMEOUT_MS - 1,
    (app: App) => {
      app.advance(1);
    },
  ],
  ["refused as stale", PATIENCE_MS, (app: App) => void app.answer(refused("stale"))],
])("a stop that has just been pressed is sent when the request before it is %s", async (_, waited, ends) => {
  const { app, first } = await stuck();
  const later = edit(app);
  app.advance(waited);
  const stop = press(app, STOP);
  ends(app);
  expect(await first).toMatchObject({ dropped: 1 });
  expect(await later).toEqual({ sent: false });
  await settle();
  expect(app.execute.mock.lastCall).toEqual([{ op: "dispatch", command: STOP }]);
  void app.answer(ok(2));
  void app.answer(ok(2, { sequence: "3" }));
  expect(await stop).toMatchObject({ outcome: { ok: true }, hurried: true });
  expect(app.pending()).toBe(0);
});
