// 前提 1 つずつ。依頼の種類ごとの組み合わせは premise.test.ts と clipPremise.test.ts が確かめる。
import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { bus, project, track } from "../test/fixtures";
import { holdsLine, members, noteThere, sameClip, sameClipSound, sameSend, trackIn } from "./premiseParts";

const at = { track: { id: 90 }, scene: { clip: 51 } };

test("a slot that is gone is not the same as an empty one", () => {
  const empty = project({ tracks: [loops([null, null])] });
  const slot = { track: { id: 90 }, scene: { id: 2 } };
  expect(sameClip(slot, { seen: empty, now: empty })).toBe(true);
  expect(sameClip(slot, { seen: empty, now: project({ tracks: [] }) })).toBe(false);
});

test("a clip without its file never counts as the same sound", () => {
  const whole = project({ tracks: [loops([audioClip({ id: 51 }), null])], assets: [BREAK] });
  const bare = { ...whole, assets: [] };
  expect(sameClipSound(at, { seen: whole, now: whole })).toBe(true);
  expect(sameClipSound(at, { seen: bare, now: bare })).toBe(false);
  // オーディオクリップには、指せるノートがない。
  expect(noteThere({ ...at, note: { id: 1 } }, { seen: whole, now: whole })).toBe(false);
});

test("a send that was not there must still not be there", () => {
  const send = { to: 20, level_db: -6, pre: false };
  const without = project({ tracks: [track(), bus("return")] });
  const having = project({ tracks: [track({ sends: [send] }), bus("return")] });
  const pair = { track: { id: 10 }, to: { id: 20 } };
  expect(sameSend(pair, { seen: without, now: without })).toBe(true);
  expect(sameSend(pair, { seen: having, now: having })).toBe(true);
  expect(sameSend(pair, { seen: without, now: having })).toBe(false);
  expect(sameSend(pair, { seen: having, now: without })).toBe(false);
});

test("tracks are found by their ID", () => {
  const song = project({ tracks: [track(), bus("return")] });
  expect(trackIn(song, { id: 20 })?.role).toBe("return");
  expect(trackIn(song, { id: 1 })).toBeUndefined();
  expect(members(song, { id: 10 })).toBe(members(song, { id: 20 }));
});

test("an LFO is found by its ID on its own track", () => {
  const lfo = { id: 30, shape: "sine" as const, rate: { beats: 4 }, phase: 0, seed: 1, targets: [] };
  const seen = project({ tracks: [{ ...track(), lfos: [lfo] }, bus("return")] });
  const remove = { type: "lfo_remove", track: { id: 10 }, lfo: { id: 30 } } as const;
  expect(holdsLine(remove, { seen, now: seen })).toBe(true);
  expect(holdsLine(remove, { seen, now: project({ tracks: [track()] }) })).toBe(false);
  expect(holdsLine({ ...remove, track: { id: 20 } }, { seen, now: seen })).toBe(false);
  const add = { type: "lfo_add", track: { id: 10 }, shape: "sine", rate: { hz: 1 } } as const;
  expect(holdsLine(add, { seen, now: seen })).toBe(true);
  expect(holdsLine(add, { seen, now: project({ tracks: [] }) })).toBe(false);
});
