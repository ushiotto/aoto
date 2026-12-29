// 仕事の結果を待つところと、下の帯に出す文。
import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import type { Job, Refusal, Request } from "../types";
import { ASK_MS, cancelJobRequest, createJobs, jobText, MAX_EARLY, type HeardEnd } from "./jobs";
import type { Delivery } from "./outbox";
import type { Outcome } from "./refusal";

const JOB = "00000000000000a1.7";
const SAVE: Request = { op: "save", path: "/tmp/b.aoto" };
const CANCELLED: Refusal = { kind: "cancelled", message: "cancelled" };
const job = (change: Partial<Job> = {}): Job => ({
  id: JOB,
  kind: "import",
  state: "running",
  done_bytes: 0,
  ...change,
});
const delivered = (outcome: Outcome): Delivery => ({ sent: true, request: SAVE, outcome, dropped: 0 });
const started = delivered({ ok: true, view: view({ started: JOB, job: job() }) });
const ended = (change: Partial<HeardEnd>): HeardEnd => ({ id: JOB, request: SAVE, ...change });

/** 時計を手で進めるアプリ役。 */
function bench() {
  const timers = new Set<() => void>();
  const execute = vi.fn<(request: Request) => Promise<Outcome>>();
  const jobs = createJobs({
    execute,
    after: (ms, run) => {
      expect(ms).toBe(ASK_MS);
      timers.add(run);
      return () => {
        timers.delete(run);
      };
    },
  });
  const tick = () => {
    const due = [...timers];
    timers.clear();
    for (const run of due) run();
  };
  return { jobs, execute, tick, timers };
}

test("a request that started no job keeps its own result", async () => {
  const { jobs, timers } = bench();
  const plain = delivered({ ok: true, view: view() });
  const refused = delivered({ ok: false, refusal: CANCELLED });
  await expect(jobs.settled(plain)).resolves.toBe(plain);
  await expect(jobs.settled(refused)).resolves.toBe(refused);
  await expect(jobs.settled({ sent: false })).resolves.toEqual({ sent: false });
  expect(timers.size).toBe(0);
});

test("a request that started a job gets the result of the job, whether it passed or not", async () => {
  const { jobs, timers } = bench();
  const after = view({ path: "/tmp/b.aoto", sequence: "9" });
  const saved = jobs.settled(started);
  jobs.ended(ended({ id: "00000000000000a1.6", view: view() }));
  jobs.ended(ended({ view: after }));
  await expect(saved).resolves.toEqual(delivered({ ok: true, view: after }));
  expect(timers.size).toBe(0);

  const other = bench();
  const stopped = other.jobs.settled(started);
  other.jobs.ended(ended({ refusal: CANCELLED }));
  await expect(stopped).resolves.toEqual(delivered({ ok: false, refusal: CANCELLED }));
});

test("the end may arrive before the answer that says the job was started", async () => {
  const { jobs, execute } = bench();
  jobs.ended(ended({ refusal: CANCELLED }));
  await expect(jobs.settled(started)).resolves.toEqual(delivered({ ok: false, refusal: CANCELLED }));
  expect(execute).not.toHaveBeenCalled();
});

const OUTLINE = "00000000000000a1.8";
const DRAW: Request = { op: "sound_outline", path: "/s/kick.wav", seen: "1" };

test.each([
  { first: "the outline", order: [OUTLINE, JOB] },
  { first: "the import", order: [JOB, OUTLINE] },
])(
  "an outline and an import that both end before their answers keep their own results ($first first)",
  async ({ order }) => {
    const { jobs, execute, timers } = bench();
    for (const id of order) jobs.ended(ended({ id, view: view({ path: `/tmp/${id}.aoto` }) }));
    const read = job({ id: OUTLINE, kind: "outline" });
    const drawing: Outcome = { ok: true, view: view({ started: OUTLINE, read }) };
    await expect(jobs.settled({ sent: true, request: DRAW, outcome: drawing, dropped: 0 })).resolves.toMatchObject({
      request: DRAW,
      outcome: { ok: true, view: { path: `/tmp/${OUTLINE}.aoto` } },
    });
    await expect(jobs.settled(started)).resolves.toMatchObject({
      request: SAVE,
      outcome: { ok: true, view: { path: `/tmp/${JOB}.aoto` } },
    });
    expect(execute).not.toHaveBeenCalled();
    expect(timers.size).toBe(0);
  },
);

test("ends that nobody claims are forgotten, and the app is asked for them instead", async () => {
  const { jobs, execute, tick } = bench();
  jobs.ended(ended({ refusal: CANCELLED }));
  for (let other = 0; other < MAX_EARLY; other += 1) {
    jobs.ended(ended({ id: `00000000000000b1.${String(other)}`, refusal: CANCELLED }));
  }
  const done: Outcome = { ok: true, view: view({ job: job({ state: "done" }) }) };
  execute.mockResolvedValueOnce(done);
  const saved = jobs.settled(started);
  tick();
  await expect(saved).resolves.toEqual(delivered(done));
});

test("when the end never arrives, the app is asked until the job is over", async () => {
  const { jobs, execute, tick, timers } = bench();
  const done: Outcome = { ok: true, view: view({ job: job({ state: "done" }), sequence: "9" }) };
  execute.mockResolvedValueOnce({ ok: true, view: view({ job: job() }) }).mockResolvedValueOnce(done);
  const saved = jobs.settled(started);
  tick();
  await vi.waitFor(() => {
    expect(timers.size).toBe(1);
  });
  tick();
  await expect(saved).resolves.toEqual(delivered(done));
  expect(execute.mock.calls).toEqual([[{ op: "job_status", job: JOB }], [{ op: "job_status", job: JOB }]]);
  expect(timers.size).toBe(0);
});

test("cancelling names the job on screen", () => {
  expect(cancelJobRequest(JOB)).toEqual({ op: "job_cancel", job: JOB });
});

test("the text says what is going on and how far it is", () => {
  const MIB = 1024 * 1024;
  expect(jobText(job())).toBe("音声ファイルの取り込み…");
  expect(jobText(job({ total_bytes: 0 }))).toBe("音声ファイルの取り込み…");
  expect(jobText(job({ done_bytes: 430.5 * MIB, total_bytes: 1024 * MIB }))).toBe(
    "音声ファイルの取り込み 42% (430 / 1024 MiB)",
  );
  expect(jobText(job({ kind: "save", done_bytes: 1023.9 * MIB, total_bytes: 1024 * MIB }))).toBe(
    "音声ファイルごとの保存 99% (1023 / 1024 MiB)",
  );
  expect(jobText(job({ state: "cancelling", done_bytes: MIB, total_bytes: MIB }))).toBe(
    "音声ファイルの取り込みをやめています…",
  );
});

test("an export whose end never arrives is over when the app says that it is done", async () => {
  const { jobs, execute, tick } = bench();
  const running = job({ kind: "export" });
  const done: Outcome = { ok: true, view: view({ export: job({ kind: "export", state: "done" }) }) };
  execute.mockResolvedValueOnce(done);
  const written = jobs.settled(delivered({ ok: true, view: view({ started: JOB, export: running }) }));
  tick();
  await expect(written).resolves.toEqual(delivered(done));
});
