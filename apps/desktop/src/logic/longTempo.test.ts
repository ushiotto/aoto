import { expect, test, vi } from "vitest";
import type { ClipTempo, JobId } from "../types";
import type { Delivery } from "./outbox";
import type { OutsideRequest } from "./request";
import { view } from "../test/fixtures";
import { createLongAsker, hearClip, jobOf, longDetail, longText, type LongTempo } from "./longTempo";

const TEMPO: ClipTempo = {
  asset: 7,
  content: { bytes: 9, sha256: "long" },
  span: { start: 48_000, end: 48_000 * 7200 },
  sample_rate: 48_000,
  estimate: { state: "known", bpm: 120, half: 60, double: 240, first_frame: 96_000, steady: true },
  offers: [],
  streamed: true,
};
const AT = { track: 10, clip: 51 };
const SENT = { sent: true, request: hearClip(AT), dropped: 0 } as const;

/** 頼みを手で進めるアプリ役。 */
function scene() {
  const begun: ((job: JobId) => void)[] = [];
  const end: ((delivery: Delivery) => void)[] = [];
  const told: LongTempo[] = [];
  const cancel = vi.fn<(job: JobId) => void>();
  const send = vi.fn<(request: OutsideRequest, quiet: boolean, begin: (job: JobId) => void) => Promise<Delivery>>(
    (_, __, begin) => {
      begun.push(begin);
      return new Promise((resolve) => {
        end.push(resolve);
      });
    },
  );
  const asker = createLongAsker({ send, cancel, changed: (now) => void told.push(now) });
  const finish = async (at: number, delivery: Delivery) => {
    end[at]?.(delivery);
    await Promise.resolve();
    await Promise.resolve();
  };
  return { asker, begun, finish, told, cancel, send };
}

const done = (tempo?: ClipTempo): Delivery => ({
  ...SENT,
  outcome: { ok: true, view: { ...view(), ...(tempo && { clip_tempo: tempo }) } },
});
const refused = (kind: "replaced" | "not_answering"): Delivery => ({
  ...SENT,
  outcome: { ok: false, refusal: { kind, message: kind } },
});

test("nothing is read before it is asked, and the answer is told", async () => {
  const { asker, begun, finish, told, send } = scene();
  expect(send).not.toHaveBeenCalled();
  asker.start(AT);
  expect(send.mock.calls[0]?.[0]).toEqual({ op: "clip_tempo", track: { id: 10 }, scene: { clip: 51 } });
  expect(told.at(-1)).toEqual({ state: "asking", job: null });
  begun[0]?.("a.1");
  expect(told.at(-1)).toEqual({ state: "asking", job: "a.1" });
  await finish(0, done(TEMPO));
  expect(told.at(-1)).toEqual({ state: "told", tempo: TEMPO });
});

test("a stop cancels the job, even one that had not begun, and its answer is not used", async () => {
  const { asker, begun, finish, told, cancel } = scene();
  asker.start(AT);
  begun[0]?.("a.1");
  asker.stop();
  expect(cancel).toHaveBeenCalledWith("a.1");
  await finish(0, done(TEMPO));
  expect(told.at(-1)).toEqual({ state: "idle" });
  asker.start(AT);
  asker.stop();
  expect(cancel).toHaveBeenCalledTimes(1);
  begun[1]?.("a.2");
  expect(cancel).toHaveBeenLastCalledWith("a.2");
  await finish(1, done(TEMPO));
  expect(told.at(-1)).toEqual({ state: "idle" });
});

test("a job that ended without an answer says why", async () => {
  const { asker, finish, told } = scene();
  const ends = [refused("replaced"), refused("not_answering"), done()];
  for (const [at, delivery] of ends.entries()) {
    asker.start(AT);
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ終わらせる
    await finish(at, delivery);
  }
  const failed = told.filter((now) => now.state === "failed").map(({ text }) => text);
  expect(failed).toHaveLength(3);
  expect(failed[0]).toBe("ほかの音を読むために、聞くのをやめました");
  expect(new Set(failed).size).toBe(3);
});

test("the progress is that of its own job only", () => {
  const other = { id: "a.9", kind: "outline", state: "running", done_bytes: 5, total_bytes: 9 } as const;
  expect(jobOf("a.1", other)).toEqual({ id: "a.1", kind: "tempo", state: "running", done_bytes: 0 });
  expect(jobOf("a.9", other)).toBe(other);
});

test("an answer about a part says that it is about a part", () => {
  expect(longText(TEMPO)).toBe("聞こえたテンポ 120 BPM、1 拍め 2 秒");
  const part = { ...TEMPO, span: { start: 48_000, end: 48_000 * 20_000 }, heard_until: 48_000 * 14_401 };
  expect(longText(part)).toBe("はじめの 4 時間だけを聞いて、聞こえたテンポ 120 BPM、1 拍め 2 秒");
  expect(longDetail(TEMPO)).toContain("およそ 14396 拍");
  const unknown = { ...TEMPO, estimate: { state: "unknown", why: { reason: "no_pulse" } } } as const;
  expect(longDetail(unknown)).not.toContain("拍まで");
});
