// 答えより先に描かれた自分の結果を見て押した操作は、もとのつながりの続き。ほかの誰かの変更を見て押したものは、続きにしない。
import { expect, test, vi } from "vitest";
import { at, faster, ok, outboxApp as app, refused, tempo, undo } from "../test/outboxHarness";
import { track, view } from "../test/fixtures";
import type { Request } from "../types";
import { createChains } from "./chains";

// #243: ② が待っているあいだに、① の結果が、答えより先に届いた読みで描かれた。
test("an action pressed on one's own result, seen before its answer, goes on after what was waiting", async () => {
  const { outbox, answer, execute, expectations } = app();
  const all = Promise.all([
    outbox.send(at(4), faster),
    outbox.send(at(4), faster),
    // 読みの答えで、① のあとが描かれている。そこで 2 つ。
    outbox.send(at(5, tempo(121)), faster),
    outbox.send(at(5, tempo(121)), faster),
  ]);
  await answer(ok(5, tempo(121)));
  await answer(ok(6, tempo(122)));
  // ② の答えが片づいてから、まだ ① のあとの画面で 1 つ、② のあとの画面で 1 つ。どれも同じつながりの続き。
  await vi.waitFor(() => {
    expect(execute).toHaveBeenCalledTimes(3);
  });
  const behind = outbox.send(at(5, tempo(121)), faster);
  const last = outbox.send(at(6, tempo(122)), faster);
  await answer(ok(7, tempo(123)));
  await answer(ok(8, tempo(124)));
  await answer(ok(9, tempo(125)));
  await answer(ok(10, tempo(126)));
  await Promise.all([all, behind, last]);
  expect(expectations()).toEqual([4, 5, 6, 7, 8, 9]);
  expect(execute.mock.calls.map(([request]) => request)).toMatchObject(
    [121, 122, 123, 124, 125, 126].map((bpm) => ({ command: { bpm } })),
  );
});

test("a newer view of the same revision, a launch or a loaded sound, does not cut the chain", async () => {
  const { outbox, answer, expectations } = app();
  const first = outbox.send(at(4), undo);
  const second = outbox.send(at(4, { sequence: "9" }), undo);
  await answer(ok(5, { sequence: "10" }));
  await answer(ok(6, { sequence: "11" }));
  await Promise.all([first, second]);
  expect(expectations()).toEqual([4, 5]);
});

test("a change of others is still refused, after one's own request and before it", async () => {
  // 自分の ① のあとで、CLI が変えた (6)。それを見て押した ③ は、② が通っていないことも知らない。
  const after = app();
  const three = [at(4), at(4), at(6)].map((seen) => after.outbox.send(seen, undo));
  await after.answer(ok(5));
  await after.answer(refused("stale"));
  await Promise.all(three);
  expect(after.expectations()).toEqual([4, 5]);
  // ② が無ければ、③ は、見ていた 6 を前提に送る。
  const alone = app();
  const two = [at(4), at(6)].map((seen) => alone.outbox.send(seen, undo));
  await alone.answer(ok(5));
  await alone.answer(ok(7));
  await Promise.all(two);
  expect(alone.expectations()).toEqual([4, 6]);
  // CLI が先に変えていた (5)。① が断られ、それを見て押した ② も、送らない。
  const before = app();
  const both = [at(4), at(5)].map((seen) => before.outbox.send(seen, undo));
  await before.answer(refused("stale"));
  await Promise.all(both);
  expect(before.expectations()).toEqual([4]);
});

test("what was confirmed on one's own result still expects exactly that", async () => {
  const { outbox, answer, expectations } = app();
  const edits = [outbox.send(at(4), undo), outbox.send(at(4), undo)];
  const replace = outbox.send(at(5), (base): Request => ({ op: "new", expected_revision: base.revision }), true);
  await answer(ok(5));
  await answer(ok(6));
  await answer(refused("stale"));
  await Promise.all([...edits, replace]);
  expect(expectations()).toEqual([4, 5, 5]);
});

const letGo = (): Request => ({
  op: "touch",
  gesture: "g",
  grip: { type: "released", at: 1 },
  commands: [],
  moves: [],
});

test("a request without a revision proves nothing about what was seen", async () => {
  const { outbox, answer, expectations } = app();
  const all = Promise.all([outbox.send(at(4), letGo), outbox.send(at(4), undo), outbox.send(at(5), undo)]);
  // 5 が描かれたあと、CLI が 6 にし、そのあとで通った。③ は、6 を見ていない。
  await answer(ok(6));
  await answer(ok(7));
  await answer(refused("stale"));
  await all;
  expect(expectations()).toEqual([null, 6, 5]);
});

/** トラック 1 つの、番号 `number` のスロット。 */
const lists = (list: null[] | null, number = 3) => ({
  project: { ...view().project, tracks: [{ ...track(), clips: { at: number, list } }] },
});

test("what was read after the first press fills the lists that the chain did not have", () => {
  const chains = createChains();
  const own = chains.enter(at(4, lists(null)), false);
  const known = () => own.base.project.tracks[0]?.clips.list;
  expect(known()).toBeNull();
  // 番号の違う並びは、別の中身。
  expect(chains.enter(at(4, lists([null], 2)), false)).toBe(own);
  expect(known()).toBeNull();
  expect(chains.enter(at(4, lists([null])), false)).toBe(own);
  expect([known(), own.base.revision]).toEqual([[null], 4]);
});
