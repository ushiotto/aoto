// 答えを待つ・確かめるあいだに、文書や一覧が替わったとき。
import { expect, test } from "vitest";
import { refusedWith } from "../test/choiceHarness";
import { tick } from "../test/closeHarness";
import { SONG, NEXT, A, B, CLEAN, DIRTY, RECOVER_A, DISCARD_A, IDLE, after, started } from "../test/recoveryScene";
import type { View } from "../types";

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
  expect(scene.last()).toEqual({
    phase: "recovered",
    at: expect.objectContaining({ path: "/music/copy.aoto", dirty: false }),
    work: WORK,
  });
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
  ["the work is gone", after([B], { sequence: "7" }), "その作業は、もう残っていません"],
  ["the document was replaced", { ...ANOTHER, recovery: [A, B] }, "確かめているあいだに、別の文書に替わりました"],
])("a late refusal does not ask about force when %s", async (_, now, reason) => {
  const scene = started();
  scene.answers.push(refusedWith("conflict"));
  const arrive = await recovering(scene);
  scene.recoveries.see(now);
  await arrive();
  expect(scene.last()).toMatchObject({ phase: "list", error: reason });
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
