// 画面だけの「選んでいるもの」: 欄の持ち主はついていき、持っているクリップは、使えなくなったら放す。
import { expect, test } from "vitest";
import { clip, project, track } from "../test/fixtures";
import { NOTHING_PICKED, pick, pickedIn, type Picked } from "./picked";

const at = { track: 11, scene: 2 };
const lifted = { clip: 50, from: { track: 10, scene: 1 }, way: "move" } as const;
const some: Picked = { selected: { track: 10, scene: 1 }, lifted, chain: 10, face: "routing" };

test("the panel follows the selected track, but the panel of the master and a closed one stay", () => {
  expect(pick(some, { kind: "selected", at })).toEqual({ ...some, selected: at, chain: 11 });
  expect(pick({ ...some, chain: "master" }, { kind: "selected", at }).chain).toBe("master");
  expect(pick({ ...some, chain: null }, { kind: "selected", at }).chain).toBeNull();
});

test("the panel opens on the face that was asked for, or on the last one", () => {
  expect(pick(some, { kind: "chain", host: 11 })).toEqual({ ...some, chain: 11 });
  expect(pick(some, { kind: "chain", host: null, face: "devices" })).toEqual({ ...some, chain: null, face: "devices" });
});

test("a clip is held until it is let go, gone, or in another document", () => {
  expect(pick(NOTHING_PICKED, { kind: "lifted", lifted }).lifted).toBe(lifted);
  expect(pick(some, { kind: "lifted", lifted: null })).toEqual({ ...some, lifted: null });
  const here = project({ tracks: [track({ clips: [clip({ id: 50 }), null] })] });
  expect(pickedIn(some, here, true)).toEqual(some);
  expect(pickedIn(some, project({ tracks: [track()] }), true)).toEqual({ ...some, lifted: null });
  // 別の文書では、ID が同じでも、何も選んでいない。
  expect(pickedIn(some, here, false)).toEqual({ ...NOTHING_PICKED, face: "routing" });
});
