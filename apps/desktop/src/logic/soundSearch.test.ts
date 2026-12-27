// 見つけた音を 1 ページずつ読む手順。相手は src/test/soundBench.ts。
import { expect, test } from "vitest";
import { bench, many, names, settle } from "../test/soundBench";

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

test("a job of the same lane takes its turn between two pages, and the reading goes on after it", async () => {
  const app = bench(many(1800, "kick"));
  const steps: string[] = [];
  app.search.need(1800);
  app.search.ask("");
  const [begun, second] = ["first", "second"].map((name) =>
    app.search.between(() => {
      steps.push(`${name} after ${String(app.log.length)}`);
      return Promise.resolve(name);
    }),
  );
  expect(steps, "読んでいるページを待つ").toEqual([]);
  await app.answer();
  expect([await begun, await second]).toEqual(["first", "second"]);
  expect(steps).toEqual(["first after 1", "second after 1"]);
  await settle();
  await app.answerAll();
  expect(app.list().sounds.length).toBe(1800);
  await expect(app.search.between(() => Promise.reject(new Error("no")))).rejects.toThrow("no");
  app.search.again();
  expect(app.asked).toHaveLength(1);
});

test("no page is read during a job of the same lane, even if nothing was being read when it began", async () => {
  const app = bench(many(1800, "kick"));
  app.search.ask("");
  await app.answerAll();
  await app.search.between(() => {
    app.search.need(1800);
    expect(app.asked).toEqual([]);
    return Promise.resolve();
  });
  expect(app.asked).toHaveLength(1);
});

test("what a folder request answered is shown, and leaves the sounds as they are", async () => {
  const app = bench(many(3, "kick"));
  app.search.ask("");
  await app.answerAll();
  app.search.heard({ folders: [], index: { state: "missing" } });
  expect(app.list().report?.folders).toEqual([]);
  expect(app.list().sounds.length).toBe(3);
});
