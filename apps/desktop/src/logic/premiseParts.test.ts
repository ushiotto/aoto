// 前提 1 つずつ。依頼の種類ごとの組み合わせは premise.test.ts と clipPremise.test.ts が確かめる。
import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { bus, project, track } from "../test/fixtures";
import { members, noteThere, sameClip, sameClipSound, sameSend, trackIn } from "./premiseParts";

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
