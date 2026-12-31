import { expect, test } from "vitest";
import { refusedWith } from "../test/choiceHarness";
import { tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import {
  SONG,
  NEXT,
  A,
  B,
  BROKEN,
  CLEAN,
  DIRTY,
  RECOVER_A,
  DISCARD_A,
  IDLE,
  after,
  started,
} from "../test/recoveryScene";
import type { View } from "../types";
import { offers, shelfOf } from "./recovery";

test("work left by the previous run is offered at start as one list, without sending anything", () => {
  const { last, sent } = started();
  expect(last()).toEqual({
    phase: "list",
    shelf: { entries: [B, A, BROKEN], bytes: 300 },
    error: null,
  });
  expect(sent).toEqual([]);
  expect(started(view()).states).toEqual([]);
});

test("the open file's own work comes first, then the newest", () => {
  const own = { ...A, current: true };
  expect(shelfOf({ ...CLEAN, recovery: [B, BROKEN, own] }).entries).toEqual([own, B, BROKEN]);
  // 合計が届いていなければ、足し合わせる。
  const { recovery_bytes: _, ...untold } = CLEAN;
  expect(shelfOf(untold).bytes).toBe(A.bytes + B.bytes + BROKEN.bytes);
});

/** 別の文書 (`SONG`) を開いたところ。 */
const opened = (change: Partial<View>) => view({ ...CLEAN, document: NEXT, sequence: "6", path: SONG, ...change });

test("opening a file offers only when that file has work left", () => {
  const own = { ...A, current: true };
  expect(offers(CLEAN, opened({ recovery: [own, B] }))).toBe(true);
  expect(offers(CLEAN, opened({ recovery: [A, B] }))).toBe(false);
  // 新規 (まだファイルのない文書) では出さない。同じ文書の、あとの表示でも出さない。
  expect(offers(CLEAN, opened({ path: null, recovery: [{ ...BROKEN, current: true }] }))).toBe(false);
  expect(offers(CLEAN, { ...CLEAN, path: SONG, recovery: [own] })).toBe(false);
});

test("later sends nothing, keeps the work, and stays closed until it is asked for", () => {
  const { recoveries, sent, last, states } = started();
  recoveries.choose("later");
  expect(last()).toEqual(IDLE);
  recoveries.see(after([A, B, BROKEN]));
  expect(states).toHaveLength(2);
  recoveries.open();
  expect(last()).toMatchObject({ phase: "list", shelf: { entries: [B, A, BROKEN] } });
  expect(sent).toEqual([]);
});

test("recovering into a document without unsaved edits sends one request and shows how much came back", async () => {
  const { recoveries, sent, answers, last } = started();
  const work = { journal: A.journal, entries: 4, dropped_last_entry: true };
  const recovered = after([B], { document: NEXT, path: SONG, dirty: true, recovered: work });
  answers.push({ ok: true, view: recovered });
  recoveries.pick("recover", A.journal);
  await tick();
  expect(sent).toEqual([RECOVER_A]);
  expect(last()).toMatchObject({ phase: "recovered", at: { path: SONG, dirty: true }, work });
  // 取り戻した文書が描かれても、結果を見せたまま。閉じたあとも、尋ね直さない。
  recoveries.see({ ...recovered, recovery: [{ ...B, current: true }] });
  expect(last()).toMatchObject({ phase: "recovered" });
  // 保存されたら、「まだ保存していません」とは言わない。
  recoveries.see({ ...recovered, dirty: false, sequence: "7" });
  expect(last()).toMatchObject({ phase: "recovered", at: { path: SONG, dirty: false }, work });
  recoveries.choose("done");
  expect(last()).toEqual(IDLE);
});

test("recovering over unsaved edits asks first, and replaces only the state that was seen", async () => {
  const { recoveries, app, sent, answers, last } = started(DIRTY);
  recoveries.pick("recover", A.journal);
  await tick();
  expect(last()).toEqual({ phase: "unsaved", entry: A, seen: DIRTY });
  expect(sent).toEqual([]);
  // 確かめているあいだに CLI が編集した。その編集は確かめていないので、見ていた revision のまま送り、断られる。
  app.view = { ...DIRTY, revision: 8, sequence: "8" };
  answers.push(refusedWith("stale"));
  recoveries.choose("recover_anyway");
  await tick();
  expect(sent).toEqual([RECOVER_A]);
  expect(last()).toMatchObject({ phase: "list" });
  expect(last()).toHaveProperty("error", expect.stringContaining("why"));
});

test("a file that does not match needs a second answer before force is sent", async () => {
  const { recoveries, sent, answers, last } = started();
  answers.push(refusedWith("conflict"));
  recoveries.pick("recover", A.journal);
  await tick();
  expect(sent).toEqual([RECOVER_A]);
  expect(last()).toEqual({ phase: "mismatch", entry: A, seen: CLEAN, unread: null });
  // 「それでも」でない選択では、送らない。
  recoveries.choose("recover_anyway");
  await tick();
  expect(sent).toHaveLength(1);
  recoveries.choose("recover_force");
  await tick();
  expect(sent.at(-1)).toEqual({ ...RECOVER_A, force: true });
});

test("a file that cannot be looked at offers the same way on, with the reason", async () => {
  const { recoveries, sent, answers, last } = started();
  const why = { name: "project_not_read", of: { path: SONG, why: "gone" } } as const;
  answers.push({ ok: false, refusal: { kind: "rejected", message: "why", app: why } });
  recoveries.pick("recover", A.journal);
  await tick();
  expect(last()).toEqual({ phase: "mismatch", entry: A, seen: CLEAN, unread: "gone" });
  recoveries.choose("recover_force");
  await tick();
  expect(sent.at(-1)).toEqual({ ...RECOVER_A, force: true });
});

test("discarding asks first; going back keeps the work", async () => {
  const { recoveries, sent, answers, last } = started();
  recoveries.pick("discard", A.journal);
  await tick();
  expect(last()).toEqual({ phase: "discard", entry: A });
  recoveries.choose("back");
  expect(last()).toMatchObject({ phase: "list" });
  expect(sent).toEqual([]);

  recoveries.pick("discard", A.journal);
  answers.push({ ok: true, view: after([B]) });
  recoveries.choose("discard_confirmed");
  await tick();
  expect(sent).toEqual([DISCARD_A]);
  expect(last()).toMatchObject({ phase: "list", shelf: { entries: [B] }, error: null });
});

test("discarding the last one closes the list", async () => {
  const { recoveries, answers, last } = started({ ...CLEAN, recovery: [A] });
  recoveries.pick("discard", A.journal);
  answers.push({ ok: true, view: after([]) });
  recoveries.choose("discard_confirmed");
  await tick();
  expect(last()).toEqual(IDLE);
});

test("unreadable work cannot be recovered, only discarded", async () => {
  const { recoveries, sent, last } = started();
  recoveries.pick("recover", BROKEN.journal);
  await tick();
  expect(sent).toEqual([]);
  recoveries.pick("discard", BROKEN.journal);
  expect(last()).toEqual({ phase: "discard", entry: BROKEN });
});

test("work that is already gone is not asked for again", async () => {
  const { recoveries, app, sent, last } = started();
  app.view = after([B]);
  recoveries.pick("recover", A.journal);
  await tick();
  expect(sent).toEqual([]);
  expect(last()).toMatchObject({ phase: "list", shelf: { entries: [B] }, error: "その作業は、もう残っていません" });
});

test("an old view never opens or changes the list; a newer one keeps it current", () => {
  const { recoveries, states, last } = started();
  recoveries.see({ ...after([]), sequence: "4" });
  recoveries.see({ ...after([]), sequence: "5" });
  expect(states).toHaveLength(1);
  recoveries.see(after([B]));
  expect(last()).toMatchObject({ phase: "list", shelf: { entries: [B] } });
  recoveries.see(after([], { sequence: "7" }));
  expect(last()).toEqual(IDLE);
});

test("a question is withdrawn when its work, or the document it would replace, is gone", async () => {
  const discarding = started();
  discarding.recoveries.pick("discard", A.journal);
  discarding.recoveries.see(after([B]));
  expect(discarding.last()).toMatchObject({ phase: "list", shelf: { entries: [B] } });

  const replacing = started(DIRTY);
  replacing.recoveries.pick("recover", A.journal);
  await tick();
  replacing.recoveries.see(after([A], { document: NEXT }));
  expect(replacing.last()).toMatchObject({ phase: "list" });
});

test("once dismissed, a late answer opens nothing", async () => {
  const scene = started();
  const { recoveries, answers, last } = scene;
  answers.push(refusedWith("conflict"));
  const release = scene.hold();
  recoveries.pick("recover", A.journal);
  await tick();
  recoveries.dismiss();
  release();
  await tick();
  expect(last()).toEqual(IDLE);
});

test("an app that does not answer the read returns to the list with the reason", async () => {
  const { recoveries, app, timers, last } = started();
  app.answering = false;
  recoveries.pick("recover", A.journal);
  await tick();
  timers.at(-1)?.();
  await tick();
  expect(last()).toMatchObject({ phase: "list", error: "アプリのいまの状態を読めませんでした" });
});
