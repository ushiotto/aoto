// 画面だけの「選んでいるもの」: 欄の持ち主はついていき、持っているクリップは、使えなくなったら放す。
import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { windowed } from "../test/summary";
import { drawnIn, NOTHING_PICKED, pick, pickedIn, type Picked } from "./picked";
import { NO_SIDES } from "./sides";
import { LINE_CLOSED } from "./songLine";

const at = { track: 11, scene: 2 };
const lifted = { clip: 50, from: { track: 10, scene: 1 }, way: "move" } as const;
const some: Picked = {
  selected: { track: 10, scene: 1 },
  lifted,
  chain: 10,
  face: "routing",
  song: false,
  songLine: LINE_CLOSED,
  ...NO_SIDES,
};

test("the panel follows the selected track, but the panel of the master and a closed one stay", () => {
  expect(pick(some, { kind: "selected", at })).toEqual({
    ...some,
    selected: at,
    chain: 11,
    songLine: { ...LINE_CLOSED, track: 11 },
  });
  expect(pick({ ...some, chain: "master" }, { kind: "selected", at }).chain).toBe("master");
  expect(pick({ ...some, chain: null }, { kind: "selected", at }).chain).toBeNull();
});

test("choosing what is chosen already changes nothing, unless the panel has to come along", () => {
  const chosen = pick(some, { kind: "selected", at });
  expect(pick(chosen, { kind: "selected", at: { ...at } })).toBe(chosen);
  expect(pick({ ...chosen, chain: 10 }, { kind: "selected", at }).chain).toBe(11);
});

test("the panel opens on the face that was asked for, or on the last one", () => {
  expect(pick(some, { kind: "chain", host: 11 })).toEqual({ ...some, chain: 11 });
  expect(pick(some, { kind: "chain", host: null, face: "devices" })).toEqual({ ...some, chain: null, face: "devices" });
});

test("a clip is held until it is let go, gone, or in another document", () => {
  expect(pick(NOTHING_PICKED, { kind: "lifted", lifted }).lifted).toBe(lifted);
  expect(pick(some, { kind: "lifted", lifted: null })).toEqual({ ...some, lifted: null });
  const here = project({ tracks: [track({ clips: [clip({ id: 50 }), null] })] });
  expect(pickedIn(some, here, here)).toEqual(some);
  expect(pickedIn(some, project({ tracks: [track()] }), here)).toEqual({ ...some, lifted: null });
  // 別の文書では、ID が同じでも、何も選んでいない。
  expect(pickedIn(some, here, null)).toEqual({ ...NOTHING_PICKED, face: "routing" });
  // 音を探す欄は、文書のものではない。
  const sides = { browser: true, wide: true, front: "browser" } as const;
  expect(pickedIn({ ...some, ...sides }, here, null)).toEqual({ ...NOTHING_PICKED, ...sides, face: "routing" });
});

test("the selection follows the selected clip wherever it went, forward and back, and stays otherwise", () => {
  const held = clip({ id: 50 });
  const song = (bass: (typeof held | null)[], drums: (typeof held | null)[]) =>
    project({ tracks: [track({ clips: bass }), track({ id: 11, clips: drums })] });
  const [home, away] = [song([held, null], [null, null]), song([null, null], [null, held])];
  const there = pickedIn(some, away, home);
  // 線の欄のトラックも、ついていく。
  expect(there).toEqual({
    ...some,
    selected: { track: 11, scene: 2 },
    lifted: null,
    chain: 11,
    songLine: { ...LINE_CLOSED, track: 11 },
  });
  expect(pickedIn(there, home, away)).toEqual({ ...some, lifted: null, songLine: { ...LINE_CLOSED, track: 10 } });
  // 消えた、空のスロットを選んでいた、別のクリップが動いた。
  expect(pickedIn(some, song([null, null], [null, null]), home).selected).toEqual(some.selected);
  const empty = { ...some, selected: { track: 10, scene: 2 } };
  expect(pickedIn(empty, away, home).selected).toEqual(empty.selected);
  expect(pickedIn({ ...some, selected: null }, away, home).selected).toBeNull();
});

test("the panel keeps the last view that has the content of the chosen clip, and of no other", () => {
  const first = { track: 10, scene: 1 };
  const second = { track: 10, scene: 2 };
  const seen = view({ project: project({ tracks: [track({ clips: [clip({ id: 50 }), clip({ id: 51 })] })] }, 50) });
  const bare = windowed(seen, null);
  expect(drawnIn(seen, first, null)).toBe(seen);
  expect(drawnIn(bare, first, seen)).toBe(seen);
  expect(drawnIn(bare, second, seen)).toBeNull();
  expect(drawnIn({ ...bare, document: "a.9" }, first, seen)).toBeNull();
  expect(drawnIn(bare, null, seen)).toBeNull();
  // スロットが分からないあいだは、閉じない。別の文書なら、前のものは見せない。
  const tracks = seen.project.tracks.map((own) => ({ ...own, clips: { at: 9, list: null } }));
  const unknown = { ...bare, project: { ...bare.project, tracks } };
  expect(drawnIn(unknown, first, seen)).toEqual({ ...seen, kept: "lists" });
  expect(drawnIn({ ...unknown, document: "a.9" }, first, seen)).toBeNull();
});

test("the song stays open through edits and choices, and another document opens on the session", () => {
  const open = pick(some, { kind: "song", open: true });
  expect(open).toEqual({ ...some, song: true });
  expect(pick(open, { kind: "song", open: true })).toBe(open);
  expect(pick(open, { kind: "selected", at }).song).toBe(true);
  expect(pick(open, { kind: "chain", host: null }).song).toBe(true);
  const { project: now } = view();
  expect(pickedIn(open, now, now).song).toBe(true);
  expect(pickedIn(open, now, null).song).toBe(false);
});

test("the line below the song keeps its track and value while it is closed, until another document", () => {
  const open = pick(some, { kind: "line", change: { open: true } });
  const shown = pick(open, { kind: "line", change: { track: 11, value: "track_mix/pan" } });
  const closed = pick(shown, { kind: "line", change: { open: false } });
  expect(closed.songLine).toEqual({ open: false, track: 11, values: new Map([[11, "track_mix/pan"]]) });
  expect(pick(closed, { kind: "line", change: { open: false } })).toBe(closed);
  const here = project({ tracks: [track()] });
  expect(pickedIn(shown, here, here).songLine).toBe(shown.songLine);
  expect(pickedIn(shown, here, null).songLine).toEqual(LINE_CLOSED);
});
