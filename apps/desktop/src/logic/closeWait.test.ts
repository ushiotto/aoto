// 窓を閉じるとき、送り終えていない操作を待つこと (src/logic/close.ts)。閉じるために、操作を黙って捨てない。
import { expect, test } from "vitest";
import { closeScene as scene, tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import { CLOSE_WAIT_MS } from "./close";

const CLEAN = view({ path: "/music/song.aoto" });

test("pending requests are waited for, visibly, before anything is decided", async () => {
  const { closer, pending, idle, sent, states, timers } = scene(CLEAN);
  Object.assign(pending, { unanswered: 1, queued: 2 });
  closer.request();
  await tick();
  expect(states).toEqual([{ phase: "waiting", pending: 3 }]);
  expect(sent).toEqual([]);
  expect(timers.map((timer) => timer.ms)).toEqual([CLOSE_WAIT_MS]);
  idle.settle({ done: 3, refused: 0, unsent: 0 });
  await tick();
  expect(timers[0]?.cancelled).toBe(true);
  expect(states.at(-1)).toEqual({ phase: "closed" });
});

test("requests that were not sent or were refused while waiting are reported, never dropped silently", async () => {
  const { closer, pending, idle, sent, last } = scene(CLEAN);
  Object.assign(pending, { unanswered: 1, queued: 2 });
  closer.request();
  await tick();
  idle.settle({ done: 0, refused: 1, unsent: 2 });
  await tick();
  expect(last()).toEqual({ phase: "unfinished", cause: "lost", unsent: 2, refused: 1 });
  expect(sent).toEqual([]);
  // 人が、それでも閉じると決めたら、続ける。
  closer.choose("wait");
  expect(last()?.phase).toBe("unfinished");
  closer.choose("proceed");
  await tick();
  expect(last()).toEqual({ phase: "closed" });
});

test("a wait that runs out keeps the window open and reports what is still pending", async () => {
  const { closer, pending, idle, timers, sent, last } = scene(CLEAN);
  Object.assign(pending, { unanswered: 1, queued: 1 });
  closer.request();
  await tick();
  timers[0]?.run();
  await tick();
  expect(last()).toEqual({ phase: "unfinished", cause: "timeout", pending: 2 });
  // 遅れて終わっても、もう閉じない (人が決める)。
  idle.settle({ done: 2, refused: 0, unsent: 0 });
  await tick();
  expect(sent).toEqual([]);
  closer.choose("proceed");
  expect(last()?.phase).toBe("unfinished");
  Object.assign(pending, { unanswered: 0, queued: 0 });
  closer.choose("wait");
  await tick();
  expect(last()).toEqual({ phase: "closed" });
});

test("cancelling while waiting stops the close; the requests finish as usual and nothing closes afterwards", async () => {
  const { closer, pending, idle, sent, last } = scene(CLEAN);
  Object.assign(pending, { unanswered: 1, queued: 0 });
  closer.request();
  await tick();
  closer.choose("cancel");
  idle.settle({ done: 1, refused: 0, unsent: 0 });
  await tick();
  expect(sent).toEqual([]);
  expect(last()).toEqual({ phase: "idle" });
});
