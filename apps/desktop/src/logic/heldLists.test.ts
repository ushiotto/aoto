import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { songWorld, withoutLists } from "../test/songWorld";

test("a song that did not change is kept from the view that brought it", () => {
  const world = songWorld();
  world.hear(world.change({}));
  world.hear(world.change({}));
  expect(world.songs()).toEqual({ 1: [0, 4], 2: [8] });
  world.hear(world.change({ songs: { 1: [0], 2: [8] } }));
  expect(world.songs()).toEqual({ 1: [0], 2: [8] });
  expect(world.counts).toEqual({ read: 0, filled: 0 });
  expect(world.timers.size).toBe(0);
});

test("a missing song is told apart from an empty one, and read once however many views lack it", async () => {
  const world = songWorld();
  // 届かなかった
  world.change({});
  world.hear(world.change({}));
  world.hear(world.change({ songs: { 1: [0, 4], 2: [8], 3: [] } }));
  expect(world.songs()).toEqual({ 1: null, 2: null });
  expect(world.counts.read).toBe(1);
  await world.answer();
  expect(world.songs()).toEqual({ 1: [0, 4], 2: [8] });
  expect(world.counts.read).toBe(1);
  expect(world.timers.size).toBe(0);
});

test("a read that fails is tried again after a pause that doubles, one at a time", async () => {
  const world = songWorld();
  world.change({});
  world.hear(world.change({}));
  const pauses: (number | null)[] = [];
  for (let tries = 0; tries < 8; tries += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 読みは 1 つずつ断られる
    await world.answer(true);
    expect(world.reads.length).toBe(0);
    // 待っているあいだに届いた表示では、読みはじめない。
    world.hear(world.change({}));
    expect(world.counts.read).toBe(tries + 1);
    pauses.push(world.wait());
  }
  expect(pauses).toEqual([1000, 2000, 4000, 8000, 16_000, 30_000, 30_000, 30_000]);
  await world.answer();
  expect(world.songs()).toEqual({ 1: [0, 4], 2: [8] });
  expect(world.timers.size).toBe(0);
});

test("a read without an answer is given up, and its late answer still counts", async () => {
  const world = songWorld();
  world.change({});
  world.hear(world.change({}));
  expect(world.wait()).toBe(5000);
  await world.answer();
  expect(world.songs()).toEqual({ 1: [0, 4], 2: [8] });
  world.wait();
  expect(world.counts.read).toBe(1);
  expect(world.timers.size).toBe(0);
});

test("an answer that comes after giving up is drawn, also when it is newer than what is shown", async () => {
  const world = songWorld();
  world.change({});
  world.hear(world.change({}));
  world.wait();
  world.change({ songs: { 1: [30] } });
  await world.answer();
  expect(world.songs()).toEqual({ 1: [30] });
});

test("a song that comes late, in an older view, fills the newer one", () => {
  const world = songWorld();
  const late = world.change({});
  world.hear(world.change({}));
  expect(world.songs()).toEqual({ 1: null, 2: null });
  world.hear(late);
  expect(world.songs()).toEqual({ 1: [0, 4], 2: [8] });
  expect(world.sequence()).toBe("2");
});

test("a late view of the document before does not take the songs of this one away", () => {
  const world = songWorld();
  const late = world.change({});
  world.hear(world.change({ document: 2, songs: { 1: [20] } }));
  world.hear(late);
  world.hear(world.change({}));
  expect(world.songs()).toEqual({ 1: [20] });
  expect(world.counts.read).toBe(0);
});

test("a song that comes after a newer one does not take its place", () => {
  const world = songWorld();
  const late = world.change({});
  world.hear(world.change({ songs: { 1: [0], 2: [9] }, slots: { 1: [70], 2: [71] } }));
  world.hear(late);
  world.hear(world.change({}));
  expect(world.songs()).toEqual({ 1: [0], 2: [9] });
  expect(world.slots()).toEqual({ 1: [70], 2: [71] });
  expect(world.counts.read).toBe(0);
});

test("slots that did not come are unknown, not empty, and the songs beside them stay", async () => {
  const world = songWorld();
  world.hear(world.change({}));
  expect(world.slots()).toEqual({ 1: [null], 2: [null] });
  world.change({ slots: { 1: [70] } });
  world.hear(world.change({}));
  expect(world.slots()).toEqual({ 1: null, 2: [null] });
  expect(world.songs()).toEqual({ 1: [0, 4], 2: [8] });
  await world.answer();
  expect(world.slots()).toEqual({ 1: [70], 2: [null] });
  expect(world.counts).toEqual({ read: 1, filled: 1 });
});

test("a view to send from gets the lists of its own state, or none", async () => {
  const world = songWorld();
  world.hear(world.change({}));
  world.change({ slots: { 1: [70] } });
  const short = world.arrive(world.change({}));
  const filled = world.forSending(short);
  await world.answer();
  await world.answer();
  expect((await filled)?.project.tracks[0]?.clips.list?.map((own) => own?.id)).toEqual([70]);
  world.change({ slots: { 1: [71] } });
  const old = world.arrive(world.change({}));
  world.change({ slots: { 1: [72] } });
  const none = world.forSending(old);
  await world.answer();
  await world.answer();
  expect(await none).toBeNull();
});

test("the same number in another document is another song", () => {
  const world = songWorld();
  const first = world.change({ songs: { 1: [0] } });
  world.hear(first);
  // 新しい文書の revision は 0 からなので、番号が重なる。並びの付いた表示は、届かなかった。
  world.hear(withoutLists(first, world.change({ document: 2, songs: { 1: [20] } })));
  expect(world.songs()).toEqual({ 1: null });
  expect(world.counts.read).toBe(1);
});

test("whatever is lost or late, every list shown is the one of its state, or is being read", async () => {
  const seen = { missing: 0, lost: 0, late: 0, refused: 0, replaced: 0 };
  for (let seed = 1; seed <= 200; seed += 1) {
    const world = songWorld();
    const roll = dice(seed);
    const pick = (sides: number) => Math.floor(roll() * sides);
    // oxlint-disable-next-line no-await-in-loop -- 出来事は 1 つずつ起こす
    for (let step = 0; step < 50; step += 1) await world.happen(pick);
    // oxlint-disable-next-line no-await-in-loop -- 出来事は 1 つずつ起こす
    await world.settle();
    expect(world.problems, `seed ${seed}`).toEqual([]);
    for (const name of ["missing", "lost", "late", "refused", "replaced"] as const) seen[name] += world.seen[name];
  }
  // 試しが、試したいことを起こしている。
  expect(Math.min(...Object.values(seen))).toBeGreaterThan(100);
});
