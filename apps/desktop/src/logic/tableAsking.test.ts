import { expect, test, vi } from "vitest";
import type { Job, JobId, TableCutReport } from "../types";
import { AGAIN_MS, createAsker, type Asked, type Wanted } from "./tableAsking";

const REPORT: TableCutReport = {
  name: "a.wav",
  sample_rate: 48_000,
  mixed: false,
  frames: 1000,
  start: 0,
  end: 1000,
  cycle: { type: "pitch" },
  fade: 0.125,
  waves: [],
};
const running = (id: JobId, kind: Job["kind"] = "bounce"): Job => ({ id, kind, state: "running", done_bytes: 0 });
/** 届いた答えの続きが、終わるまで。 */
const settle = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
};

/** 尋ねる先を、手で進める。 */
function scene() {
  const flights: { question: string; begun: (job: JobId) => void; end: (asked: Asked) => void }[] = [];
  const stop = vi.fn<(job: JobId) => void>();
  const timers: { ms: number; act: () => void }[] = [];
  const asker = createAsker({
    stop,
    after: (ms, act) => {
      const own = { ms, act };
      timers.push(own);
      return () => {
        timers.splice(timers.indexOf(own), 1);
      };
    },
  });
  const want = (question: string | null, job: Job | null = null) => {
    const ask: Wanted["ask"] = (begun) =>
      new Promise((end) => {
        flights.push({ question: question ?? "", begun, end });
      });
    asker.want({ question, job, ask });
  };
  const asked = () => flights.map((flight) => flight.question);
  const flight = (at: number) => {
    const own = flights[at];
    if (own === undefined) throw new Error(`尋ねていません: ${at}`);
    return own;
  };
  return { asker, want, asked, flight, stop, timers };
}

test("a question is asked once, and its answer is kept", async () => {
  const { asker, want, asked, flight } = scene();
  want(null);
  expect(asked()).toEqual([]);
  want("a");
  want("a");
  flight(0).begun("1.1");
  // 自分の仕事は、ほかの仕事ではない。
  want("a", running("1.1", "table_cut"));
  expect(asker.state().other).toBeNull();
  flight(0).end({ report: REPORT });
  await settle();
  want("a");
  expect(asked()).toEqual(["a"]);
  expect(asker.state().answer).toEqual({ question: "a", report: REPORT });
});

test("a newer question stops the older one, and only the newest is asked", async () => {
  const { asker, want, asked, flight, stop } = scene();
  want("a");
  want("b");
  want("c");
  // 名前が届くまでは、やめられない。
  expect(stop).not.toHaveBeenCalled();
  flight(0).begun("1.1");
  want("c", running("1.1", "table_cut"));
  expect(stop.mock.calls).toEqual([["1.1"]]);
  expect(asked()).toEqual(["a"]);
  want("c");
  flight(0).end("stopped");
  await settle();
  expect(asked()).toEqual(["a", "c"]);
  expect(asker.state().refused).toBeNull();
});

test("while another job runs nothing is asked, and it is asked when the job has ended", () => {
  const { asker, want, asked } = scene();
  const bounce = running("2.1");
  want("a", bounce);
  expect(asked()).toEqual([]);
  expect(asker.state().other).toBe(bounce);
  want("a");
  expect(asked()).toEqual(["a"]);
  expect(asker.state().other).toBeNull();
});

test("a job that came first is waited for a while, not asked against in a loop", async () => {
  const { want, asked, flight, timers } = scene();
  want("a");
  flight(0).end("busy");
  await settle();
  want("a");
  expect(asked()).toEqual(["a"]);
  expect(timers.map(({ ms }) => ms)).toEqual([AGAIN_MS]);
  timers[0]?.act();
  expect(asked()).toEqual(["a", "a"]);
});

test.each<[string, Asked, string]>([
  ["a refusal", { why: "音がない" }, "音がない"],
  ["a stop by a person", "stopped", "やめました"],
])("%s is said and not asked again until something else was chosen", async (_, end, why) => {
  const { asker, want, asked, flight } = scene();
  want("a");
  flight(0).begun("1.1");
  flight(0).end(end);
  await settle();
  want("a");
  expect(asked()).toEqual(["a"]);
  expect(asker.state().refused?.why).toContain(why);
  want("b");
  expect(asker.state().refused).toBeNull();
  flight(1).end({ report: REPORT });
  await settle();
  want("a");
  expect(asked()).toEqual(["a", "b", "a"]);
});

test("closing stops what is asked, also when its job gets its name later, and asks nothing more", async () => {
  const early = scene();
  early.want("a");
  early.flight(0).begun("1.1");
  early.asker.leave();
  expect(early.stop.mock.calls).toEqual([["1.1"]]);

  const late = scene();
  late.want("a");
  late.asker.leave();
  late.flight(0).begun("1.2");
  expect(late.stop.mock.calls).toEqual([["1.2"]]);
  late.flight(0).end("stopped");
  await settle();
  expect(late.asked()).toEqual(["a"]);

  const waiting = scene();
  waiting.want("a");
  waiting.flight(0).end("busy");
  await settle();
  waiting.asker.leave();
  expect(waiting.timers).toEqual([]);
});
