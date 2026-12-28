import { expect, test, vi } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import { tick } from "../test/closeHarness";
import { dice } from "../test/dice";
import { openClipWorld } from "../test/openClipWorld";
import { windowed } from "../test/summary";
import type { View } from "../types";
import { lacks } from "./clipContent";
import { createOpenClip, readAgainMs, READ_TIMEOUT_MS, type OpenClipDeps } from "./openClip";
import type { Outcome } from "./refusal";

const HOOK = clip({ id: 51, notes: [note({ id: 101 })] });
const SONG = windowed(
  view({ revision: 3, sequence: "3", project: project({ tracks: [track({ clips: [clip({ id: 50 }), HOOK] })] }) }),
  50,
);
const FIRST = { track: 10, scene: 1 };
const SECOND = { track: 10, scene: 2 };
/** クリップ 51 が、revision `at` で変わったあとの表示。 */
const changed = (at: number): View => ({
  ...SONG,
  revision: at,
  sequence: String(at),
  project: {
    ...SONG.project,
    tracks: SONG.project.tracks.map((own) => ({
      ...own,
      clips: own.clips.map((one) => one && { ...one, changed_at: one.id === 51 ? at : 0 }),
    })),
  },
});
/** クリップ 51 を、`from` の状態で読んだ答え。 */
const READ = windowed(SONG, 51);
const reading = (from: View = SONG): Outcome => ({
  ok: true,
  view: { ...from, project: { ...from.project, open: HOOK } },
});
const REFUSED: Outcome = { ok: false, refusal: { kind: "rejected", message: "no such clip" } };
function owned(answer: Outcome) {
  const read = vi.fn<OpenClipDeps["read"]>().mockResolvedValue(answer);
  const opened = vi.fn<OpenClipDeps["opened"]>();
  const unread = vi.fn<OpenClipDeps["unread"]>();
  const timers: { ms: number; run: () => void }[] = [];
  const after: OpenClipDeps["after"] = (ms, run) => {
    const timer = { ms, run };
    timers.push(timer);
    return () => {
      if (timers.includes(timer)) timers.splice(timers.indexOf(timer), 1);
    };
  };
  const pass = () => {
    const due = timers.shift();
    due?.run();
    return due?.ms;
  };
  return { read, opened, unread, pass, timers, owner: createOpenClip({ read, after, opened, unread }) };
}

test("a clip is read once when it is opened, by its ids, and told once", async () => {
  const { read, opened, owner, timers } = owned(reading());
  owner.want(SONG, null);
  owner.want(null, SECOND);
  expect(read).not.toHaveBeenCalled();
  owner.want(SONG, SECOND);
  owner.want({ ...SONG, revision: 4 }, SECOND);
  await tick();
  expect(read.mock.calls).toEqual([[{ op: "clip_detail", track: { id: 10 }, scene: { clip: 51 } }]]);
  expect(opened).toHaveBeenCalledExactlyOnceWith(READ);
  expect(timers).toEqual([]);
});

test("while the app keeps refusing, the pause between the reads grows, and the reason is told once", async () => {
  const { read, opened, unread, owner, pass, timers } = owned(REFUSED);
  owner.want(SONG, SECOND);
  const pauses: (number | undefined)[] = [];
  for (let turn = 0; turn < 7; turn += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 1 回ずつ読み直す
    await tick();
    pauses.push(pass());
  }
  expect(pauses).toEqual([1, 2, 4, 8, 16, 30, 30].map((seconds) => seconds * 1000));
  expect(unread.mock.calls).toEqual([[expect.stringContaining("no such clip")]]);
  await tick();
  read.mockResolvedValue(reading());
  pass();
  await tick();
  expect(opened).toHaveBeenCalledExactlyOnceWith(READ);
  owner.want(READ, SECOND);
  expect(unread).toHaveBeenLastCalledWith(null);
  expect(timers).toEqual([]);
});

test("a read without an answer is asked again, and nothing is asked any more when the clip is left", async () => {
  const { read, unread, owner, pass, timers } = owned(REFUSED);
  read.mockReturnValue(new Promise(() => {}));
  owner.want(SONG, SECOND);
  expect(pass()).toBe(READ_TIMEOUT_MS);
  expect(unread).toHaveBeenLastCalledWith("答えがありません");
  expect(pass()).toBe(readAgainMs(0));
  expect(read).toHaveBeenCalledTimes(2);
  read.mockResolvedValue(REFUSED);
  owner.want(changed(4), SECOND);
  await tick();
  owner.want(SONG, null);
  expect(timers).toEqual([]);
  expect(unread).toHaveBeenLastCalledWith(null);
});

test("an answer newer than the screen is taken in whole, though the notice of the change was lost", async () => {
  const { opened, owner, timers } = owned(reading(changed(7)));
  owner.want(SONG, SECOND);
  await tick();
  expect(opened).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ revision: 7 }));
  expect(timers).toEqual([]);
});

test("whatever clip a view carries, the open one stays in it while it has not changed", async () => {
  const { owner } = owned(reading());
  owner.want(SONG, SECOND);
  await tick();
  expect(owner.seen({ ...SONG, revision: 9 }).project.open).toBe(HOOK);
  // 変わったもの、別の文書のものには、入れない。
  expect(lacks(owner.seen(changed(9)), 51)).toBe(true);
  expect(lacks(owner.seen({ ...SONG, document: "a.9" }), 51)).toBe(true);
});

test("a late view with older content does not take the place of the newer content", async () => {
  const { owner } = owned(reading(changed(7)));
  owner.want(SONG, SECOND);
  await tick();
  owner.seen(READ);
  expect(owner.seen({ ...changed(7), revision: 8 }).project.open).toBe(HOOK);
});

test("the view that a request is made from gets the content of that very state, or nothing", async () => {
  const { read, owner } = owned(reading());
  owner.want(SONG, FIRST);
  await tick();
  read.mockClear();
  expect((await owner.forSending(SONG, 51))?.project.open).toBe(HOOK);
  // 読んだあとは、開いているほうに戻す。
  expect(read.mock.calls.map(([request]) => request)).toMatchObject([{ scene: { clip: 51 } }, { scene: { clip: 50 } }]);
  // 新しすぎる中身も、古い中身も、入れない。
  read.mockResolvedValue(reading(changed(4)));
  await expect(owner.forSending(SONG, 51)).resolves.toBeNull();
  await expect(owner.forSending(changed(5), 51)).resolves.toBeNull();
  read.mockResolvedValue(REFUSED);
  await expect(owner.forSending(SONG, 51)).resolves.toBeNull();
});

test("late, swapped, refused and lost answers never show the notes of another state, nor take away what did not change", async () => {
  const seen = { asked: 0, refused: 0, lost: 0, lateShown: 0, kept: 0 };
  for (let seed = 1; seed <= 200; seed += 1) {
    const world = openClipWorld();
    const roll = dice(seed);
    const pick = (sides: number) => Math.floor(roll() * sides);
    // oxlint-disable-next-line no-await-in-loop -- 出来事は 1 つずつ起こす
    for (let step = 0; step < 50; step += 1) await world.happen(pick);
    // oxlint-disable-next-line no-await-in-loop -- 出来事は 1 つずつ起こす
    await world.settle();
    expect(world.problems, `seed ${seed}`).toEqual([]);
    for (const name of ["asked", "refused", "lost", "lateShown", "kept"] as const) seen[name] += world.counts[name];
  }
  // 試しが、試したいことを起こしている。
  expect(Math.min(...Object.values(seen))).toBeGreaterThan(200);
});
