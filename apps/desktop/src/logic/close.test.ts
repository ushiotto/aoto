import { expect, test } from "vitest";
import { closeScene as scene, refused, tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import type { Request } from "../types";
import { EXIT_WAIT_MS, READ_WAIT_MS } from "./close";

const CLEAN = view({ path: "/music/song.aoto" });
const DIRTY = view({ path: "/music/song.aoto", dirty: true, revision: 3 });
const UNSAVED = view({ dirty: true, revision: 1 });
const SEEN = { expected_document: DIRTY.document, expected_revision: 3 };
const QUIT = { op: "quit", discard: false, ...SEEN };
const DISCARD = { op: "quit", discard: true, ...SEEN };
const SAVE: Request = { op: "save", path: null, ...SEEN };

test("a clean document with nothing pending closes at once: one quit request, without discard", async () => {
  const { closer, sent, states } = scene(CLEAN);
  closer.request();
  await tick();
  expect(sent).toEqual([{ op: "quit", discard: false, expected_document: CLEAN.document, expected_revision: 0 }]);
  expect(states).toEqual([{ phase: "reading" }, { phase: "working", doing: "closing" }, { phase: "closed" }]);
});

test("a dirty document asks, and sends nothing until the answer", async () => {
  const { closer, sent, last } = scene(DIRTY);
  closer.request();
  await tick();
  expect(last()).toEqual({ phase: "confirm", path: "/music/song.aoto", error: null });
  expect(sent).toEqual([]);
});

test("cancel keeps the window open and sends nothing; the next close asks again", async () => {
  const { closer, sent, states, last } = scene(DIRTY);
  closer.request();
  await tick();
  closer.choose("cancel");
  await tick();
  expect(last()).toEqual({ phase: "idle" });
  expect(sent).toEqual([]);
  expect(states).not.toContainEqual({ phase: "closed" });
  closer.request();
  await tick();
  expect(last()?.phase).toBe("confirm");
});

test("discard sends quit --discard, expecting exactly what was asked about", async () => {
  const { closer, sent, last } = scene(DIRTY);
  closer.request();
  await tick();
  closer.choose("discard");
  await tick();
  expect(sent).toEqual([DISCARD]);
  expect(last()).toEqual({ phase: "closed" });
});

test("save sends the save, and quits without discard only after it went through", async () => {
  const { closer, sent, states, saveRequest } = scene(DIRTY);
  closer.request();
  await tick();
  closer.choose("save");
  await tick();
  expect(saveRequest).toHaveBeenCalledExactlyOnceWith(DIRTY);
  expect(sent).toEqual([SAVE, QUIT]);
  expect(states.slice(-3)).toEqual([
    { phase: "working", doing: "saving" },
    { phase: "working", doing: "closing" },
    { phase: "closed" },
  ]);
});

test("a save that fails keeps the window open and says why; nothing is discarded", async () => {
  const { closer, sent, states, answers, last } = scene(DIRTY);
  closer.request();
  await tick();
  answers.push(refused("rejected", "disk full"));
  closer.choose("save");
  await tick();
  expect(sent).toEqual([SAVE]);
  expect(last()).toEqual({ phase: "aborted", reason: "保存できませんでした: disk full" });
  expect(states).not.toContainEqual({ phase: "closed" });
});

test("a project without a file asks where to save; giving up the file dialog returns to the question", async () => {
  const { closer, sent, saveRequest, last } = scene(UNSAVED);
  saveRequest.mockResolvedValueOnce(null);
  closer.request();
  await tick();
  expect(last()).toEqual({ phase: "confirm", path: null, error: null });
  closer.choose("save");
  await tick();
  expect(sent).toEqual([]);
  expect(last()).toEqual({ phase: "confirm", path: null, error: null });
});

test("a discard refused because the document changed since the question asks again, about the new state", async () => {
  const { closer, app, sent, answers, last } = scene(DIRTY);
  closer.request();
  await tick();
  // 尋ねているあいだに、CLI が編集した。
  app.view = { ...DIRTY, revision: 4 };
  answers.push(refused("stale", "revision is 4"));
  closer.choose("discard");
  await tick();
  expect(sent).toEqual([DISCARD]);
  expect(last()).toEqual({
    phase: "confirm",
    path: "/music/song.aoto",
    error: "画面の外で変更されていたので、実行せずに読み直しました: revision is 4",
  });
  closer.choose("discard");
  await tick();
  expect(sent.at(-1)).toEqual({ ...DISCARD, expected_revision: 4 });
  expect(last()).toEqual({ phase: "closed" });
});

test("a quit refused as unsaved (edited between the read and the quit) asks instead of closing", async () => {
  const { closer, app, answers, last, states } = scene(CLEAN);
  answers.push(refused("unsaved", "unsaved changes"));
  closer.request();
  app.view = { ...CLEAN, dirty: true, revision: 1 };
  await tick();
  expect(last()).toEqual({
    phase: "confirm",
    path: "/music/song.aoto",
    error: "保存していない変更があるので、閉じませんでした: unsaved changes",
  });
  expect(states).not.toContainEqual({ phase: "closed" });
});

test("a quit that keeps being refused gives up after a few rounds instead of looping", async () => {
  const { closer, answers, sent, last } = scene(CLEAN);
  answers.push(...Array.from({ length: 10 }, () => refused("stale", "revision moved")));
  closer.request();
  await tick();
  await tick();
  expect(sent).toHaveLength(4);
  expect(last()).toEqual({
    phase: "aborted",
    reason: "画面の外で変更されていたので、実行せずに読み直しました: revision moved",
  });
});

test("when the state cannot be read the window stays open", async () => {
  const { closer, app, sent, last } = scene(CLEAN);
  app.view = null;
  closer.request();
  await tick();
  expect(sent).toEqual([]);
  expect(last()?.phase).toBe("aborted");
});

test("a second close request and choices that do not belong to the phase do nothing", async () => {
  const { closer, sent, states } = scene(DIRTY);
  closer.choose("discard");
  closer.request();
  closer.request();
  await tick();
  expect(states.map((state) => state.phase)).toEqual(["reading", "confirm"]);
  closer.choose("wait");
  closer.choose("proceed");
  await tick();
  expect(states).toHaveLength(2);
  expect(sent).toEqual([]);
});

test("if a step throws, the window stays open", async () => {
  const { closer, saveRequest, last, sent } = scene(DIRTY);
  saveRequest.mockRejectedValueOnce(new Error("dialog failed"));
  closer.request();
  await tick();
  closer.choose("save");
  await tick();
  expect(last()).toEqual({ phase: "aborted", reason: "手順の途中で失敗しました: dialog failed" });
  expect(sent).toEqual([]);
});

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
  const { closer, app, sent, answers, last } = scene(CLEAN);
  answers.push(refused("outcome_unknown", "no answer within 10 s"));
  closer.request();
  app.view = { ...CLEAN, document: "00000000000000b2.0" };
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

test.each(["outcome_unknown", "stale", "conflict", "not_durable"] as const)(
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
