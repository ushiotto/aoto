// 止めるつもりのスペースキーは、届くまでに何があっても、曲を鳴らさない (src/logic/waiting.ts の `requestOf`)。
import { expect, test } from "vitest";
import { ok, outboxApp } from "../test/outboxHarness";
import { nameOf, playing, press, settle } from "../test/stopRandom";
import { playSpaces } from "../test/stopSpaces";
import type { SentCommand } from "./action";
import { STOP_SONG } from "./request";

const TOGGLE: SentCommand = { type: "transport_toggle" };
const SEEDS = Array.from({ length: 300 }, (_, seed) => seed + 1);

/** 押してから届くまでに、ほかの誰かが曲を止めて編集した・別の曲を開いた。止まっている曲を、押した人の見ていない中身で鳴らさない。 */
test("space pressed to stop a playing song is sent as a stop, so it cannot start one; pressed to start, it stays a toggle", async () => {
  const app = outboxApp();
  void press(app, TOGGLE);
  await settle();
  expect(app.execute.mock.calls).toEqual([[STOP_SONG]]);
  const idle = outboxApp();
  void press(idle, TOGGLE, playing(1, false));
  await settle();
  expect(idle.execute.mock.calls.map(([request]) => nameOf(request))).toEqual(["transport_toggle"]);
  expect(idle.expectations()).toEqual([1]);
});

test("whatever others do meanwhile, a press meant as a stop never starts a sound", async () => {
  let presses = 0;
  for (const seed of SEEDS) {
    // oxlint-disable-next-line no-await-in-loop -- 1 通りずつ
    const played = await playSpaces(seed);
    expect([seed, played.mistaken]).toEqual([seed, 0]);
    presses += played.presses;
  }
  // 確かめたいことが、ほんとうに起きている。
  expect(presses).toBeGreaterThan(SEEDS.length / 3);
});

test("space pressed again before the stop is answered plays again, waiting or already sent", async () => {
  const app = outboxApp();
  void press(app, TOGGLE);
  await settle();
  void press(app, TOGGLE);
  void press(app, TOGGLE);
  await app.answer(ok(1, { sequence: "2" }));
  await settle();
  await app.answer(ok(1, { sequence: "3" }));
  await settle();
  expect(app.execute.mock.calls.map(([request]) => nameOf(request))).toEqual([
    "transport_stop",
    "transport_toggle",
    "transport_stop",
  ]);
});
