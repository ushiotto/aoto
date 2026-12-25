// 保存の競合の手順 (src/logic/conflict.ts) が、古い答え・別の文書・分からない成否で、ダイアログを出したり変えたりしないこと。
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
const NEXT = "00000000000000a1.1";
const FOUND: FileIdentity = { bytes: 12, sha256: "ab".repeat(32) };
const NEWER: FileIdentity = { bytes: 12, sha256: "cd".repeat(32) };
const DIRTY = view({ path: SONG, dirty: true, revision: 3, sequence: "5" });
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

test("a refusal that arrives after the document was replaced, or saved by someone else, opens nothing", async () => {
  for (const now of [
    { ...DIRTY, document: NEXT, sequence: "6" },
    { ...DIRTY, dirty: false, sequence: "6" },
    { ...DIRTY, path: OTHER, sequence: "6" },
  ]) {
    const scene = choiceScene<ConflictState>(DIRTY);
    const conflicts = createConflicts(scene.deps);
    conflicts.see(now);
    // oxlint-disable-next-line no-await-in-loop -- 場面を 1 つずつ確かめる
    expect(await conflicts.resolve(DIRTY, refusedSave())).toBeNull();
    expect(scene.states).toEqual([]);
  }
});

test("the dialog closes when the document is replaced under it, but an old view changes nothing", async () => {
  const { conflicts, states, last, saved } = await asked();
  conflicts.see({ ...DIRTY, document: NEXT, sequence: "4" });
  conflicts.see({ ...DIRTY, revision: 4, sequence: "6" });
  expect(states).toHaveLength(1);
  conflicts.see({ ...DIRTY, document: NEXT, sequence: "7" });
  await tick();
  expect(last()).toEqual(IDLE);
  expect(saved).toEqual([null]);
});

test("an overwrite is not sent for a document that was replaced before the click arrived", async () => {
  const { conflicts, app, sent, last } = await asked();
  app.view = { ...DIRTY, document: NEXT, sequence: "6" };
  conflicts.choose("overwrite");
  await tick();
  expect(sent).toEqual([]);
  expect(last()).toEqual(IDLE);
});

test.each(["outcome_unknown", "not_durable", "quitting"] as const)(
  "%s ends the question without claiming a save",
  async (kind) => {
    const { conflicts, answers, last, saved } = await asked();
    answers.push(refusedWith(kind));
    conflicts.choose("overwrite");
    await tick();
    expect(last()).toEqual(IDLE);
    expect(saved).toEqual([null]);
  },
);

test.each(["locked", "rejected", "stale"] as const)(
  "%s changed nothing: the question stays, with the reason",
  async (kind) => {
    const { conflicts, answers, last } = await asked();
    answers.push(refusedWith(kind));
    conflicts.choose("overwrite");
    await tick();
    expect(last()).toMatchObject({ phase: "choose", at: { found: FOUND } });
    expect(last()).toHaveProperty("error", expect.stringContaining("why"));
  },
);

test("an app that does not answer the read leaves the question open", async () => {
  const { conflicts, app, timers, sent, last } = await asked();
  app.answering = false;
  conflicts.choose("overwrite");
  await tick();
  expect(last()).toEqual({ phase: "working", doing: "overwriting" });
  timers.at(-1)?.();
  await tick();
  expect(last()).toMatchObject({ phase: "choose", error: "アプリのいまの状態を読めませんでした" });
  expect(sent).toEqual([]);
});

test("once dismissed, a late answer opens nothing", async () => {
  const scene = await asked();
  const { conflicts, answers, last, saved } = scene;
  answers.push(refusedWith("conflict", NEWER));
  const release = scene.hold();
  conflicts.choose("overwrite");
  await tick();
  conflicts.dismiss();
  release();
  await tick();
  expect(last()).toEqual(IDLE);
  expect(saved).toEqual([null]);
});
