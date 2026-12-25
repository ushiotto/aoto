import { expect, test } from "vitest";
import { choiceScene, refusedWith } from "../test/choiceHarness";
import { tick } from "../test/closeHarness";
import { recoverable, view } from "../test/fixtures";
import type { View } from "../types";
import { createRecoveries, offers, shelfOf, type RecoveryState } from "./recovery";

const SONG = "/music/song.aoto";
const NEXT = "00000000000000a1.1";
const A = recoverable({ journal: "00000000000000b1.0", path: SONG, modified_ms: 1000 });
const B = recoverable({ journal: "00000000000000b1.1", path: "/music/other.aoto", modified_ms: 2000 });
const BROKEN = recoverable({ journal: "00000000000000b1.2", path: null, problem: "not a journal" });
const CLEAN = view({ revision: 3, sequence: "5", recovery: [A, B, BROKEN], recovery_bytes: 300 });
const DIRTY: View = { ...CLEAN, dirty: true };
const SEEN = { expected_document: CLEAN.document, expected_revision: 3 };
const RECOVER_A = { op: "recover", journal: A.journal, ...SEEN };
const DISCARD_A = { op: "recovery_discard", journal: A.journal, ...SEEN };
const IDLE: RecoveryState = { phase: "idle" };
/** `current` のあとの表示 (`left` だけが残っている)。 */
const after = (left: View["recovery"], change: Partial<View> = {}): View => ({
  ...view({ ...CLEAN, sequence: "6", ...change }),
  recovery: left ?? [],
  recovery_bytes: 1,
});

/** 起動して、`current` が描かれたところ。 */
function started(current: View = CLEAN) {
  const scene = choiceScene<RecoveryState>(current);
  const recoveries = createRecoveries(scene.deps);
  recoveries.see(current);
  return { ...scene, recoveries };
}

test("work left by the previous run is offered at start as one list, without sending anything", () => {
  const { last, sent } = started();
  expect(last()).toEqual({
    phase: "list",
    shelf: { entries: [B, A, BROKEN], bytes: 300, unprotected: null },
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

test("opening a file offers only when that file has work left", () => {
  const opened = (change: Partial<View>) => view({ ...CLEAN, document: NEXT, sequence: "6", path: SONG, ...change });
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
  answers.push({ ok: true, view: after([B], { document: NEXT, path: SONG, recovered: work }) });
  recoveries.pick("recover", A.journal);
  await tick();
  expect(sent).toEqual([RECOVER_A]);
  expect(last()).toEqual({ phase: "recovered", path: SONG, work });
  // 取り戻した文書が描かれても、結果を見せたまま。閉じたあとも、尋ね直さない。
  recoveries.see(after([{ ...B, current: true }], { document: NEXT, path: SONG }));
  expect(last()).toMatchObject({ phase: "recovered" });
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
  expect(last()).toEqual({ phase: "mismatch", entry: A, seen: CLEAN });
  // 「それでも」でない選択では、送らない。
  recoveries.choose("recover_anyway");
  await tick();
  expect(sent).toHaveLength(1);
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

test("the list carries why edits are not being journalled", () => {
  const protection: View["protection"] = { state: "degraded", reason: "too much is left" };
  expect(shelfOf({ ...CLEAN, protection }).unprotected).toBe("未保存の編集を記録できていません: too much is left");
});
