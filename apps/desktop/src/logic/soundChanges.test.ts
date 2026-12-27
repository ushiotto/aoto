// 見つけた音を読むあいだに、言葉・フォルダ・ほかの仕事・欄の開け閉めが変わること。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { bench, many, names, settle } from "../test/soundBench";

test("new words win over an older page that turned out to be stale", async () => {
  const app = bench([...many(1200, "old"), ...many(2, "new")]);
  app.search.need(1200);
  app.search.open();
  app.search.ask("old");
  await app.answer();
  await app.answer();
  app.search.ask("new");
  app.becomes(many(3, "new"));
  await app.answerAll();
  expect(app.list().words).toBe("new");
  expect(names(app.list())).toEqual(many(3, "new"));
});

test("a search that began before a folder changed does not bring the old folders back", async () => {
  const app = bench(many(3, "kick"));
  app.search.open();
  const folders = [{ path: "/s", state: "scanned" } as const, { path: "/new", state: "unscanned" } as const];
  app.search.heard({ folders, index: { state: "ready", sounds: 3 } });
  await app.answer();
  expect(app.list().report?.folders).toEqual(folders);
  app.becomes(many(4, "kick"));
  await app.answerAll();
  expect(app.list().sounds.length, "探し直す").toBe(4);
});

test("scrolled back while waiting, the list stops saying so when the other job is over", async () => {
  const app = bench(many(501, "kick"));
  app.search.open();
  await app.answerAll();
  app.state.blocked = true;
  app.search.need(501);
  app.search.need(100);
  app.state.blocked = false;
  await app.tick();
  expect(app.list()).toMatchObject({ state: "settled" });
});

test("a closed panel asks nothing, and forgets that it was to ask again", async () => {
  const app = bench(many(1200, "kick"));
  app.search.need(1200);
  app.search.open();
  await app.answer();
  app.search.close();
  await app.answer();
  app.search.again();
  expect(app.asked).toEqual([]);
  app.state.blocked = true;
  app.search.open();
  expect(app.timers.size).toBe(1);
  app.search.close();
  expect(app.timers.size).toBe(0);
  app.state.blocked = false;
  app.search.open();
  await app.answerAll();
  expect(app.list()).toMatchObject({ state: "settled", matched: 1200 });
});

test("an answer without a list is a failure, and is not asked for again and again", async () => {
  const app = bench([]);
  app.search.open();
  app.asked
    .shift()
    ?.resolve({ sent: true, request: { op: "sound_search" }, outcome: { ok: true, view: view() }, dropped: 0 });
  await settle();
  expect(app.asked).toEqual([]);
  expect(app.list().state).toEqual({ why: "答えに、音の一覧がありません" });
});

test("a list that could not be read again is not shown as it was", async () => {
  const app = bench(many(3, "kick"));
  app.search.open();
  await app.answer();
  app.state.fails = "cancelled";
  app.search.again();
  expect(app.list().sounds.length, "読み直しているあいだは残す").toBe(3);
  await app.answer();
  expect(app.list().sounds).toEqual([]);
});

test("while an empty search is done again, the list does not say that there is nothing", async () => {
  const app = bench([]);
  app.search.open();
  await app.answer();
  expect(app.list().state).toBe("settled");
  app.becomes(many(2, "kick"));
  app.search.again();
  expect(app.list().state).toBe("asking");
  await app.answer();
  expect(app.list()).toMatchObject({ state: "settled", matched: 2 });
});
