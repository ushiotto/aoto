// 見つけた音を 1 ページずつ読む手順。相手は src/test/soundBench.ts。
import { expect, test } from "vitest";
import { bench, many, names } from "../test/soundBench";

test("only the pages that are looked at are read, one after another", async () => {
  const app = bench(many(1800, "kick"));
  app.search.need(200);
  app.search.open();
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
  app.search.open();
  await app.answer();
  app.search.need(100);
  await app.answerAll();
  expect(app.list().sounds.length).toBe(1000);
});

test("while one answer is on its way, only the newest words are searched next", async () => {
  const app = bench([...many(3, "kick"), ...many(2, "hat")]);
  app.search.open();
  await app.answerAll();
  for (const words of ["k", "ki", "hat"]) app.search.ask(words);
  await app.answer();
  expect(app.list().sounds).toEqual([]);
  await app.answerAll();
  expect(names(app.list())).toEqual(many(2, "hat"));
  expect(app.log.map(({ words }) => words)).toEqual([undefined, "k", "hat"]);
  expect(app.list().words).toBe("hat");
});

test("the line below shows what was typed, and not what the panel reads on its own", async () => {
  const app = bench([]);
  app.search.open();
  expect(app.asked[0]?.quiet).toBe(true);
  await app.answer();
  app.search.ask("k");
  expect(app.asked[0]?.quiet).toBe(false);
});

test("an index that changed between two pages starts the list again, without mixing the two", async () => {
  const app = bench(many(1200, "old"));
  app.search.need(1200);
  app.search.open();
  await app.answer();
  app.becomes(many(1100, "new"));
  await app.answer();
  expect(names(app.list()), "読み直すまでは、前の一覧").toEqual(many(500, "old"));
  await app.answerAll();
  expect(names(app.list())).toEqual(many(1100, "new"));
  expect(app.list()).toMatchObject({ matched: 1100, state: "settled" });
});

test("a search whose words are gone is cancelled by its name, once, and the next one waits for its end", async () => {
  const app = bench([...many(3, "kick"), ...many(2, "hat")]);
  app.search.open();
  await app.answerAll();
  app.search.ask("k");
  app.begin();
  expect(app.cancelled).toEqual([]);
  app.search.ask("ha");
  app.search.ask("hat");
  expect(app.cancelled).toEqual(["job 2"]);
  expect(app.log).toHaveLength(2);
  await app.answer();
  app.begin();
  await app.answerAll();
  expect(names(app.list())).toEqual(many(2, "hat"));
  expect(app.list().state).toBe("settled");
  app.search.ask("");
  expect(app.cancelled, "終わったものは、やめない").toEqual(["job 2"]);
});

test("words that go before the job has a name cancel it as soon as the name is known", async () => {
  const app = bench(many(3, "kick"));
  app.search.open();
  app.search.ask("kick 1");
  expect(app.cancelled).toEqual([]);
  app.begin();
  expect(app.cancelled).toEqual(["job 1"]);
  app.search.ask("kick 2");
  expect(app.cancelled).toEqual(["job 1"]);
  await app.answerAll();
  expect(names(app.list())).toEqual(["kick 2"]);
});

test("the name of a search that ended is not used for the next one", async () => {
  const app = bench(many(3, "kick"));
  app.search.open();
  app.begin();
  await app.answer();
  app.search.ask("kick 1");
  app.search.ask("kick 2");
  expect(app.cancelled, "2 つめの仕事には、まだ名前がない").toEqual([]);
  app.begin();
  expect(app.cancelled).toEqual(["job 2"]);
});

test("a page that is still wanted is not cancelled by scrolling or by closing the panel", async () => {
  const app = bench(many(1200, "kick"));
  app.search.open();
  await app.answer();
  app.search.need(1200);
  app.begin();
  app.search.need(100);
  app.search.close();
  await app.answer();
  expect(app.cancelled).toEqual([]);
  expect(app.list().sounds.length).toBe(1000);
});

test("a full queue is told, and asked again only by the user", async () => {
  const app = bench(many(3, "kick"));
  app.state.fails = "job_running";
  app.search.open();
  await app.answer();
  expect(app.list()).toHaveProperty("state.why");
  expect(app.asked).toEqual([]);
  app.state.fails = null;
  app.search.again();
  await app.answerAll();
  expect(app.list()).toMatchObject({ state: "settled", matched: 3 });
});

test("a search that failed says why, keeps the list, and reads no more until asked again", async () => {
  const app = bench(many(1200, "kick"));
  app.search.need(600);
  app.search.open();
  await app.answer();
  app.state.fails = "cancelled";
  await app.answerAll();
  expect(app.list()).toHaveProperty("state.why", "やめました。何も変わっていません: no");
  expect(app.list().sounds.length).toBe(500);
  app.search.need(1200);
  expect(app.asked).toEqual([]);
  app.state.fails = null;
  app.search.again();
  await app.answerAll();
  expect(app.list()).toMatchObject({ state: "settled", matched: 1200 });
  expect(app.list().sounds.length).toBe(1200);
});
