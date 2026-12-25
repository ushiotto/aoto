import { expect, test } from "vitest";
import { choiceScene, refusedWith } from "../test/choiceHarness";
import { tick } from "../test/closeHarness";
import { view } from "../test/fixtures";
import type { FileIdentity, Request, View } from "../types";
import { createConflicts, type ConflictState } from "./conflict";
import type { Delivery } from "./outbox";
import type { Outcome } from "./refusal";
import { saveRequest } from "./request";

const SONG = "/music/song.aoto";
const OTHER = "/music/other.aoto";
const FOUND: FileIdentity = { bytes: 12, sha256: "ab".repeat(32) };
const NEWER: FileIdentity = { bytes: 12, sha256: "cd".repeat(32) };
const DIRTY = view({ path: SONG, dirty: true, revision: 3, sequence: "5" });
const SEEN = { expected_document: DIRTY.document, expected_revision: 3 };
const OVERWRITE = { op: "save", path: SONG, overwrite: FOUND, ...SEEN };
const IDLE: ConflictState = { phase: "idle" };

/** 開いているファイルへの保存が、競合として断られた (か、`outcome` になった)。 */
const refusedSave = (
  outcome: Outcome = refusedWith("conflict", FOUND),
  request: Request = saveRequest(DIRTY, SONG),
): Delivery => ({
  sent: true,
  request,
  outcome,
  dropped: 0,
});

/** `seen` での保存が断られ、ダイアログが出ているところ。`saved` には、手順の結果が入る。 */
async function asked(delivery: Delivery = refusedSave(), seen: View = DIRTY) {
  const scene = choiceScene<ConflictState>(seen);
  const conflicts = createConflicts(scene.deps);
  conflicts.see(seen);
  const saved: (View | null)[] = [];
  const settle = async () => {
    saved.push(await conflicts.resolve(seen, delivery));
  };
  void settle();
  await tick();
  return { ...scene, conflicts, saved };
}

test("a refused save shows the version that was found, and sends nothing until the answer", async () => {
  const { last, sent, saved } = await asked();
  expect(last()).toEqual({
    phase: "choose",
    at: { seen: DIRTY, path: SONG, found: FOUND, own: true, again: false, renewed: false },
    error: null,
  });
  expect(sent).toEqual([]);
  expect(saved).toEqual([]);
});

test.each([
  refusedSave(refusedWith("locked")),
  refusedSave({ ok: true, view: DIRTY }),
  refusedSave(refusedWith("conflict"), { op: "recover", journal: "00000000000000b1.0" }),
  { sent: false },
] satisfies Delivery[])("only a save refused as a conflict opens the dialog (%#)", async (delivery) => {
  const { states, saved } = await asked(delivery);
  expect(states).toEqual([]);
  expect(saved).toEqual([null]);
});

test("overwriting names exactly the version that was shown, on the state as it is now", async () => {
  const { conflicts, app, sent, answers, saved, last } = await asked();
  // 見ているあいだに、CLI が編集した。書くのは、いまのプロジェクト。
  app.view = { ...DIRTY, revision: 4, sequence: "6" };
  const after = { ...DIRTY, revision: 4, dirty: false, sequence: "7" };
  answers.push({ ok: true, view: after });
  conflicts.choose("overwrite");
  await tick();
  expect(sent).toEqual([{ ...OVERWRITE, expected_revision: 4 }]);
  expect(last()).toEqual(IDLE);
  expect(saved).toEqual([after]);
});

test("a file that changed again is shown again, and its new version needs a consent of its own", async () => {
  const { conflicts, sent, answers, last, saved } = await asked();
  answers.push(refusedWith("conflict", NEWER));
  conflicts.choose("overwrite");
  await tick();
  expect(last()).toMatchObject({ phase: "choose", at: { path: SONG, found: NEWER, again: true, renewed: true } });
  expect(saved).toEqual([]);
  // 前と同じ場所の押し直しは、新しい版への同意ではない: 何も送らず、新しい版を置き換えるかを、別に確かめる。
  conflicts.choose("overwrite");
  await tick();
  expect(sent).toEqual([OVERWRITE]);
  expect(last()).toMatchObject({ phase: "replace", at: { found: NEWER } });
  conflicts.choose("cancel");
  expect(last()).toMatchObject({ phase: "choose", at: { found: NEWER, renewed: true } });
  conflicts.choose("overwrite");
  conflicts.choose("overwrite_renewed");
  await tick();
  expect(sent).toEqual([OVERWRITE, { ...OVERWRITE, overwrite: NEWER }]);
});

test("the version that changed once stays marked, even when the same version is refused again", async () => {
  const { conflicts, answers, last } = await asked();
  answers.push(refusedWith("conflict", NEWER), refusedWith("conflict", NEWER));
  conflicts.choose("overwrite");
  await tick();
  conflicts.choose("overwrite");
  conflicts.choose("overwrite_renewed");
  await tick();
  expect(last()).toMatchObject({ phase: "choose", at: { found: NEWER, again: true, renewed: true } });
});

test("a refused reopening never leads straight to overwriting", async () => {
  const { conflicts, sent, answers, last } = await asked();
  conflicts.choose("reopen");
  await tick();
  answers.push(refusedWith("stale"));
  conflicts.choose("reopen_discard");
  await tick();
  conflicts.choose("overwrite");
  await tick();
  expect(sent.map(({ op }) => op)).toEqual(["open"]);
  expect(last()).toMatchObject({ phase: "replace" });
});

test("the question about the new version is withdrawn when the document is replaced", async () => {
  const { conflicts, answers, last, saved } = await asked();
  answers.push(refusedWith("conflict", NEWER));
  conflicts.choose("overwrite");
  await tick();
  conflicts.choose("overwrite");
  conflicts.see({ ...DIRTY, document: "00000000000000a1.9", sequence: "9" });
  await tick();
  expect([last(), saved]).toEqual([IDLE, [null]]);
});

test("a file that is gone cannot be overwritten or reopened", async () => {
  const { conflicts, sent, last } = await asked(refusedSave(refusedWith("conflict")));
  expect(last()).toMatchObject({ phase: "choose", at: { found: null } });
  conflicts.choose("overwrite");
  conflicts.choose("reopen");
  await tick();
  expect(sent).toEqual([]);
});

test("saving elsewhere never carries an acknowledgement; a file there starts the same question about it", async () => {
  const { conflicts, pick, sent, answers, last } = await asked();
  pick.mockResolvedValueOnce(OTHER);
  answers.push(refusedWith("conflict", NEWER));
  conflicts.choose("elsewhere");
  await tick();
  expect(pick).toHaveBeenCalledExactlyOnceWith(SONG);
  expect(sent).toEqual([{ op: "save", path: OTHER, ...SEEN }]);
  expect(last()).toMatchObject({ phase: "choose", at: { path: OTHER, found: NEWER, own: false, again: false } });
  // 別のファイルは「開き直す」ものではない。
  conflicts.choose("reopen");
  await tick();
  expect(sent).toHaveLength(1);
});

test("giving up the file dialog returns to the question", async () => {
  const { conflicts, sent, last } = await asked();
  conflicts.choose("elsewhere");
  await tick();
  expect(sent).toEqual([]);
  expect(last()).toMatchObject({ phase: "choose", error: null });
});

test("reopening with unsaved edits asks first, and discards only the edits that were seen", async () => {
  const { conflicts, app, sent, answers, last, saved } = await asked();
  conflicts.choose("reopen");
  await tick();
  expect(last()).toMatchObject({ phase: "reopen" });
  expect(sent).toEqual([]);
  // 戻れば、何も起きない。
  conflicts.choose("cancel");
  expect(last()).toMatchObject({ phase: "choose" });

  conflicts.choose("reopen");
  await tick();
  // 確かめているあいだの編集は、確かめていない: 見ていた revision のまま送り、断られたら尋ね直す。
  app.view = { ...DIRTY, revision: 9, sequence: "9" };
  answers.push(refusedWith("stale"));
  conflicts.choose("reopen_discard");
  await tick();
  expect(sent).toEqual([{ op: "open", path: SONG, ...SEEN }]);
  expect(last()).toMatchObject({ phase: "choose" });
  expect(last()).toHaveProperty("error", expect.stringContaining("why"));
  expect(saved).toEqual([]);
});

test("reopening a document without unsaved edits needs no second question, and is not a save", async () => {
  const clean = { ...DIRTY, dirty: false };
  const { conflicts, sent, saved, last } = await asked(refusedSave(), clean);
  conflicts.choose("reopen");
  await tick();
  expect(sent).toEqual([{ op: "open", path: SONG, ...SEEN }]);
  expect(last()).toEqual(IDLE);
  expect(saved).toEqual([null]);
});

test("cancelling writes nothing", async () => {
  const { conflicts, sent, saved, last } = await asked();
  conflicts.choose("cancel");
  await tick();
  expect([last(), sent, saved]).toEqual([IDLE, [], [null]]);
});
