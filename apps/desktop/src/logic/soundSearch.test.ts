// 見つけた音を 1 ページずつ読む手順を、索引が変わるアプリ役と比べる。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { FailureKind, SoundEntry, SoundReport } from "../types";
import type { Delivery } from "./outbox";
import type { OutsideRequest } from "./request";
import { createSoundSearch, NO_SOUNDS, type SoundList } from "./soundSearch";

const LIMIT = 500;
type Search = Extract<OutsideRequest, { op: "sound_search" }>;

const entry = (name: string): SoundEntry => ({ path: `/s/${name}`, folder: "/s", seen: name, bytes: 1 });
const names = (list: SoundList) => list.sounds.map(({ seen }) => seen);
const many = (count: number, of: string) => Array.from({ length: count }, (_, at) => `${of} ${String(at)}`);
const report = (page?: SoundReport["page"]): SoundReport => ({
  folders: [{ path: "/s", state: "scanned" }],
  index: { state: "ready", sounds: 1 },
  ...(page && { page }),
});

/** 届いた答えの続き (約束の連なり) を、終わりまで進める。 */
const settle = async (left = 10): Promise<void> => {
  await Promise.resolve();
  if (left > 0) await settle(left - 1);
};

/** 索引 1 つを持つアプリ役。答えは、`answer` を呼ぶまで届かない。 */
function bench(start: readonly string[]) {
  let index = start;
  let version = 0;
  let list = NO_SOUNDS;
  const state: { blocked: boolean; fails: FailureKind | null } = { blocked: false, fails: null };
  const asked: { request: Search; quiet: boolean; resolve: (delivery: Delivery) => void }[] = [];
  const log: Search[] = [];
  const timers = new Set<() => void>();
  const search = createSoundSearch({
    send: (request, quiet) =>
      new Promise((resolve) => {
        if (request.op !== "sound_search") throw new Error(request.op);
        log.push(request);
        asked.push({ request, quiet, resolve });
      }),
    after: (_, run) => {
      timers.add(run);
      return () => {
        timers.delete(run);
      };
    },
    blocked: () => state.blocked,
    changed: (changed) => {
      list = changed;
    },
  });
  const outcomeOf = ({ words = "", after }: Search): Extract<Delivery, { sent: true }>["outcome"] => {
    if (state.fails !== null) return { ok: false, refusal: { kind: state.fails, message: "no" } };
    const [from = 0, of = version] = (after ?? "").split("-").filter(Boolean).map(Number);
    if (of !== version) return { ok: false, refusal: { kind: "stale", message: "changed" } };
    const found = index.filter((name) => name.includes(words));
    const end = from + LIMIT;
    const more = end < found.length ? { next: `${String(end)}-${String(version)}` } : {};
    const page = { sounds: found.slice(from, end).map((name) => entry(name)), matched: found.length, ...more };
    return { ok: true, view: view({ sounds: report(page) }) };
  };
  /** 待っている依頼 1 つに答える。 */
  const answer = async () => {
    expect(asked.length, "1 度に頼むのは 1 つ").toBe(1);
    const one = asked.shift();
    one?.resolve({ sent: true, request: one.request, outcome: outcomeOf(one.request), dropped: 0 });
    await settle();
  };
  const answerAll = async (): Promise<void> => {
    if (asked.length === 0) return;
    await answer();
    await answerAll();
  };
  const tick = async () => {
    const due = [...timers];
    timers.clear();
    for (const run of due) run();
    await settle();
  };
  return {
    search,
    state,
    asked,
    log,
    timers,
    answer,
    answerAll,
    tick,
    list: () => list,
    becomes(next: readonly string[]) {
      index = next;
      version += 1;
    },
  };
}

test("only the pages that are looked at are read, one after another", async () => {
  const app = bench(many(1800, "kick"));
  app.search.need(200);
  app.search.ask("");
  await app.answerAll();
  expect([app.list().sounds.length, app.list().matched, app.log.length]).toEqual([500, 1800, 1]);
  app.search.need(1200);
  await app.answerAll();
  expect(app.list().sounds.length).toBe(1500);
  app.search.need(9999);
  await app.answerAll();
  expect(names(app.list())).toEqual(many(1800, "kick"));
  expect(app.log.length).toBe(4);
});

test("scrolling back stops the reading after the page that is on its way", async () => {
  const app = bench(many(3000, "kick"));
  app.search.need(3000);
  app.search.ask("");
  await app.answer();
  app.search.need(100);
  await app.answerAll();
  expect(app.list().sounds.length).toBe(1000);
});

test("while one answer is on its way, only the newest words are searched next", async () => {
  const app = bench([...many(3, "kick"), ...many(2, "hat")]);
  for (const words of ["k", "ki", "hat"]) app.search.ask(words);
  await app.answer();
  expect(app.list().sounds).toEqual([]);
  await app.answerAll();
  expect(names(app.list())).toEqual(many(2, "hat"));
  expect(app.log.map(({ words }) => words)).toEqual(["k", "hat"]);
  expect(app.list().words).toBe("hat");
});

test("the line below shows what was typed, and not what the panel reads on its own", () => {
  const typed = bench([]);
  typed.search.ask("k");
  expect(typed.asked[0]?.quiet).toBe(false);
  const opened = bench([]);
  opened.search.again();
  expect(opened.asked[0]?.quiet).toBe(true);
});

test("an index that changed between two pages starts the list again, without mixing the two", async () => {
  const app = bench(many(1200, "old"));
  app.search.need(1200);
  app.search.ask("");
  await app.answer();
  app.becomes(many(1100, "new"));
  await app.answer();
  expect(names(app.list()), "読み直すまでは、前の一覧").toEqual(many(500, "old"));
  await app.answerAll();
  expect(names(app.list())).toEqual(many(1100, "new"));
  expect(app.list()).toMatchObject({ matched: 1100, unread: null });
});

test("another job is waited for, without asking, and without losing the words", async () => {
  const app = bench(many(3, "kick"));
  app.state.blocked = true;
  app.search.ask("kick");
  expect(app.asked).toEqual([]);
  expect(app.list().waiting).toBe(true);
  await app.tick();
  expect(app.asked).toEqual([]);
  app.search.ask("kick 1");
  app.state.blocked = false;
  await app.tick();
  await app.answerAll();
  expect(names(app.list())).toEqual(["kick 1"]);
  expect(app.list().waiting).toBe(false);
  expect(app.timers.size).toBe(0);
});

test("a job that began just before the search is waited for too, on every page", async () => {
  const app = bench(many(700, "kick"));
  app.search.need(700);
  app.state.fails = "job_running";
  app.search.ask("");
  await app.answer();
  expect(app.list()).toMatchObject({ waiting: true, unread: null });
  app.state.fails = null;
  await app.tick();
  await app.answer();
  app.state.fails = "job_running";
  await app.answer();
  app.state.fails = null;
  await app.tick();
  await app.answerAll();
  expect(names(app.list())).toEqual(many(700, "kick"));
});

test("a search that failed says why, keeps the list, and reads no more until asked again", async () => {
  const app = bench(many(1200, "kick"));
  app.search.need(600);
  app.search.ask("");
  await app.answer();
  app.state.fails = "cancelled";
  await app.answerAll();
  expect(app.list().unread).toContain("やめました");
  expect(app.list().sounds.length).toBe(500);
  app.search.need(1200);
  expect(app.asked).toEqual([]);
  app.state.fails = null;
  app.search.again();
  await app.answerAll();
  expect(app.list()).toMatchObject({ unread: null, matched: 1200 });
  expect(app.list().sounds.length).toBe(1200);
});

test("what a folder request answered is shown, and leaves the sounds as they are", async () => {
  const app = bench(many(3, "kick"));
  app.search.ask("");
  await app.answerAll();
  app.search.heard({ folders: [], index: { state: "missing" } });
  expect(app.list().report?.folders).toEqual([]);
  expect(app.list().sounds.length).toBe(3);
});
