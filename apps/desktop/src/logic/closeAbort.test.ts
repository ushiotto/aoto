// 窓を閉じる手順 (src/logic/close.ts) が、分からないまま進まないこと: 成否の分からない依頼、期限、途中の再要求。
import { expect, test } from "vitest";
import { closeScene as scene, refused, tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import type { Request } from "../types";
import { EXIT_WAIT_MS } from "./close";
import { READ_WAIT_MS } from "./refusal";

const CLEAN = view({ path: "/music/song.aoto" });
const DIRTY = view({ path: "/music/song.aoto", dirty: true, revision: 3 });
const SEEN = { expected_document: DIRTY.document, expected_revision: 3 };
const QUIT = { op: "quit", discard: false, ...SEEN };
const DISCARD = { op: "quit", discard: true, ...SEEN };
const SAVE: Request = { op: "save", path: null, ...SEEN };

// レビュー (#93): 「手順の途中なら何もしない」の条件を外しても、どのテストも落ちなかった。
test("closing again while the question is up or the save is unanswered neither reads nor sends again", async () => {
  const { closer, app, sent, answers, states, holdAnswers } = scene(DIRTY);
  closer.request();
  await tick();
  expect(app.reads).toBe(1);
  const asked = states.length;
  closer.request();
  await tick();
  expect([app.reads, states.length, sent.length]).toEqual([1, asked, 0]);

  const release = holdAnswers();
  closer.choose("save");
  await tick();
  expect(sent).toEqual([SAVE]);
  closer.request();
  await tick();
  expect([app.reads, sent.length]).toEqual([1, 1]);
  expect(answers).toEqual([]);
  release();
  await tick();
  expect(sent).toEqual([SAVE, QUIT]);
  expect(states.at(-1)).toEqual({ phase: "closed" });
});

// レビュー (#93): 成否の分からない quit のあとで、読み直した別の文書に、もう 1 度 quit を送っていた。
test("a quit whose outcome is unknown is never sent again, whatever is open now", async () => {
  const { closer, app, sent, answers, last, holdAnswers } = scene(CLEAN);
  answers.push(refused("outcome_unknown", "no answer within 10 s"));
  const release = holdAnswers();
  closer.request();
  await tick();
  app.view = { ...CLEAN, document: "00000000000000b2.0" };
  release();
  await tick();
  expect(sent).toHaveLength(1);
  expect(app.reads).toBe(1);
  expect(last()).toMatchObject({ phase: "aborted" });
});

test("a stale quit is not repeated on another document", async () => {
  const { closer, app, sent, answers, last } = scene(DIRTY);
  closer.request();
  await tick();
  app.view = { ...CLEAN, document: "00000000000000a1.1" };
  answers.push(refused("stale", "another document"));
  closer.choose("discard");
  await tick();
  expect(sent).toEqual([DISCARD]);
  expect(last()).toEqual({
    phase: "aborted",
    reason: "尋ねているあいだに、別の文書に替わりました。もう 1 度閉じてください",
  });
});

test.each(["outcome_unknown", "stale", "not_durable"] as const)(
  "a save that ends in %s stops the close, even when the document reads clean afterwards",
  async (kind) => {
    const { closer, app, sent, answers, last } = scene(DIRTY);
    closer.request();
    await tick();
    answers.push(refused(kind, "?"));
    app.view = CLEAN;
    closer.choose("save");
    await tick();
    expect(sent).toEqual([SAVE]);
    expect(last()).toMatchObject({ phase: "aborted" });
  },
);

test("the first read has a deadline and can be cancelled; closing again meanwhile does nothing", async () => {
  const { closer, app, ring, sent, last } = scene(CLEAN);
  app.answering = false;
  closer.request();
  expect(last()).toEqual({ phase: "reading" });
  closer.request();
  await tick();
  expect(app.reads).toBe(1);
  closer.choose("cancel");
  expect(last()).toEqual({ phase: "idle" });

  closer.request();
  await tick();
  ring(READ_WAIT_MS);
  await tick();
  expect(last()).toEqual({ phase: "aborted", reason: "アプリから答えがありません" });
  expect(sent).toEqual([]);
  // 閉じるのをやめたところからは、もう 1 度閉じられる。
  app.answering = true;
  closer.request();
  await tick();
  expect(last()).toEqual({ phase: "closed" });
});

test("an app that does not exit after granting the quit gives the window back", async () => {
  const { closer, ring, last } = scene(CLEAN);
  closer.request();
  await tick();
  expect(last()).toEqual({ phase: "closed" });
  ring(EXIT_WAIT_MS);
  expect(last()).toEqual({ phase: "aborted", reason: "アプリを終えられませんでした" });
  closer.choose("cancel");
  expect(last()).toEqual({ phase: "idle" });
});
