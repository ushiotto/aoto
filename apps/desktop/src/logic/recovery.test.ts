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
  const recovered = after([B], { document: NEXT, path: SONG, dirty: true, recovered: work });
  answers.push({ ok: true, view: recovered });
  recoveries.pick("recover", A.journal);
  await tick();
  expect(sent).toEqual([RECOVER_A]);
  expect(last()).toEqual({ phase: "recovered", at: { path: SONG, dirty: true }, work });
  // 取り戻した文書が描かれても、結果を見せたまま。閉じたあとも、尋ね直さない。
  recoveries.see({ ...recovered, recovery: [{ ...B, current: true }] });
  expect(last()).toMatchObject({ phase: "recovered" });
  // 保存されたら、「まだ保存していません」とは言わない。
  recoveries.see({ ...recovered, dirty: false, sequence: "7" });
  expect(last()).toEqual({ phase: "recovered", at: { path: SONG, dirty: false }, work });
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

/** 答えを止めたまま、`A` を取り戻す。戻り値を呼ぶと、答えが届く。 */
async function recovering(scene: ReturnType<typeof started>) {
  const release = scene.hold();
  scene.recoveries.pick("recover", A.journal);
  await tick();
  return async () => {
    release();
    await tick();
  };
}
const WORK = { journal: A.journal, entries: 4, dropped_last_entry: false };
const RECOVERED = after([B], { document: NEXT, path: SONG, dirty: true, recovered: WORK });
const ANOTHER = after([B], { document: "00000000000000a1.2", path: "/music/other.aoto", sequence: "7" });

// 独立レビュー (#97) の再現: 答えを待つあいだに CLI が別の文書を開いても、「取り戻した文書を開いています」と出た。
test("a late success does not claim that the recovered file is open when another one is", async () => {
  const scene = started();
  scene.answers.push({ ok: true, view: RECOVERED });
  const arrive = await recovering(scene);
  scene.recoveries.see(ANOTHER);
  await arrive();
  expect(scene.last()).toMatchObject({ phase: "list", shelf: { entries: [B] } });
  expect(scene.last()).toHaveProperty("error", expect.stringContaining("別の文書"));
});

test("a late success is told from the latest view of the recovered document", async () => {
  const scene = started();
  scene.answers.push({ ok: true, view: RECOVERED });
  const arrive = await recovering(scene);
  scene.recoveries.see({ ...RECOVERED, path: "/music/copy.aoto", dirty: false, sequence: "8" });
  await arrive();
  expect(scene.last()).toEqual({ phase: "recovered", at: { path: "/music/copy.aoto", dirty: false }, work: WORK });
});

test("a success that did not come from the chosen work is not reported as its recovery", async () => {
  const scene = started();
  scene.answers.push({ ok: true, view: { ...RECOVERED, recovered: { ...WORK, journal: B.journal } } });
  await (
    await recovering(scene)
  )();
  expect(scene.last()).toMatchObject({ phase: "list" });
});

test("the result closes when another document takes the place of the recovered one", async () => {
  const scene = started();
  scene.answers.push({ ok: true, view: RECOVERED });
  await (
    await recovering(scene)
  )();
  expect(scene.last()).toMatchObject({ phase: "recovered" });
  scene.recoveries.see(ANOTHER);
  expect(scene.last()).toEqual(IDLE);
});

// 同じく: 断りを待つあいだに、その作業が一覧から消えても、force の確認が出た。
test.each([
  ["the work is gone", after([B], { sequence: "7" })],
  ["the document was replaced", { ...ANOTHER, recovery: [A, B] }],
])("a late refusal does not ask about force when %s", async (_, now) => {
  const scene = started();
  scene.answers.push(refusedWith("conflict"));
  const arrive = await recovering(scene);
  scene.recoveries.see(now);
  await arrive();
  expect(scene.last()).toMatchObject({ phase: "list", error: expect.any(String) });
  expect(scene.sent).toHaveLength(1);
});

test("giving up unsaved edits for a file that does not match needs a consent of its own", async () => {
  const { recoveries, sent, answers, last } = started(DIRTY);
  recoveries.pick("recover", A.journal);
  await tick();
  answers.push(refusedWith("conflict"));
  recoveries.choose("recover_anyway");
  await tick();
  expect(last()).toMatchObject({ phase: "mismatch" });
  // 直前と同じ場所の押し直しでは、force を送らない。
  recoveries.choose("recover_force");
  await tick();
  expect(sent).toEqual([RECOVER_A]);
  recoveries.choose("recover_mismatch");
  expect(last()).toMatchObject({ phase: "force", entry: A });
  recoveries.choose("recover_force");
  await tick();
  expect(sent.at(-1)).toEqual({ ...RECOVER_A, force: true });
});

// 独立レビュー (#97) の変異 (読み直した一覧の先頭を送る) が、どのテストにも見つからなかった。
// 確かめているあいだに、並びが [A, B] から [B, A] に替わる。
const AB: View = { ...CLEAN, recovery: [{ ...A, modified_ms: 9000 }, B] };
const reordered = (base: View): View => ({ ...base, recovery: [B, A], sequence: "6" });

test("discarding sends the chosen work after the list was reordered", async () => {
  const { recoveries, app, sent } = started(AB);
  recoveries.pick("discard", A.journal);
  app.view = reordered(AB);
  recoveries.see(app.view);
  recoveries.choose("discard_confirmed");
  await tick();
  expect(sent).toEqual([DISCARD_A]);
});

test("recovering sends the chosen work after the list was reordered", async () => {
  // 押したあと、読み直すまでのあいだに替わった。
  const clean = started(AB);
  clean.app.view = reordered(AB);
  clean.recoveries.pick("recover", A.journal);
  await tick();
  expect(clean.sent).toEqual([RECOVER_A]);
  // 確かめているあいだに替わった。
  const dirty = started({ ...AB, dirty: true });
  dirty.recoveries.pick("recover", A.journal);
  await tick();
  dirty.app.view = reordered({ ...AB, dirty: true });
  dirty.recoveries.see(dirty.app.view);
  dirty.recoveries.choose("recover_anyway");
  await tick();
  expect(dirty.sent).toEqual([RECOVER_A]);
});

test("force sends the chosen work after the list was reordered", async () => {
  const { recoveries, app, sent, answers } = started(AB);
  answers.push(refusedWith("conflict"));
  recoveries.pick("recover", A.journal);
  await tick();
  app.view = reordered(AB);
  recoveries.see(app.view);
  recoveries.choose("recover_force");
  await tick();
  expect(sent).toEqual([RECOVER_A, { ...RECOVER_A, force: true }]);
});
