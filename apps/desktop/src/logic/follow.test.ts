import { expect, test } from "vitest";
import type { FollowAction } from "../types";
import { clip, FOLLOW, project, track } from "../test/fixtures";
import {
  actionChoice,
  chanceOf,
  clearFollow,
  deedChoices,
  followWords,
  otherChoice,
  setFollowAction,
  setFollowOther,
  setFollowUnit,
  stepFollowChance,
  stepFollowCount,
} from "./follow";

const AT = { track: 10, clip: 50 };
const REFS = { track: { id: 10 }, scene: { clip: 50 } };

const riff = (follow?: FollowAction) =>
  clip({ id: 50, name: "Riff", launch: { mode: "trigger", quantize: null, ...(follow && { follow }) } });
/** クリップ 50 に `follow` が付き、別のクリップ 51 (Fill) もあるトラック。 */
const withFollow = (follow?: FollowAction) =>
  track({ id: 10, clips: [riff(follow), null, clip({ id: 51, name: "Fill" })] });
const song = (follow?: FollowAction) => project({ tracks: [withFollow(follow)] });

const SET = { type: "clip_set_follow", ...REFS, ...FOLLOW };

test("choosing what to do starts an action of every loop, always A", () => {
  expect(setFollowAction(AT, "next")(song())).toEqual({
    type: "clip_set_follow",
    ...REFS,
    count: 1,
    unit: "loops",
    a: { type: "next" },
    chance_a: 100,
    b: { type: "nothing" },
    chance_b: 0,
  });
  expect(clearFollow(AT)).toEqual({ type: "clip_clear_follow", ...REFS });
});

test("each part of an action is changed alone, from the values that are there when it is sent", () => {
  expect(setFollowAction(AT, "any")(song(FOLLOW))).toEqual({ ...SET, a: { type: "any" } });
  expect(setFollowOther(AT, "clip:51")(song(FOLLOW))).toEqual({ ...SET, b: { type: "clip", clip: { clip: 51 } } });
  expect(setFollowUnit(AT, "bars")(song(FOLLOW))).toEqual({ ...SET, unit: "bars" });
  expect(stepFollowCount(AT, 1)(song(FOLLOW))).toEqual({ ...SET, count: 3 });
  expect(stepFollowCount(AT, -1)(song({ ...FOLLOW, count: 1 }))).toBeNull();
  // 名指ししているクリップは、ほかを変えても ID のまま。
  const named: FollowAction = { ...FOLLOW, a: { type: "clip", clip: 51 } };
  expect(stepFollowCount(AT, 1)(song(named))).toEqual({ ...SET, count: 3, a: { type: "clip", clip: { clip: 51 } } });
});

test.each([
  [70, 30, 1, 80],
  [70, 30, -1, 60],
  [1, 2, 1, 40],
  [1, 2, -1, 30],
  [5, 0, -1, 90],
] as const)("the chance of A from %i : %i, stepped by %i, becomes %s %%", (chance_a, chance_b, direction, to) => {
  const sent = stepFollowChance(AT, direction)(song({ ...FOLLOW, chance_a, chance_b }));
  expect(sent).toEqual({ ...SET, chance_a: to, chance_b: 100 - to });
});

test("the chance of A does not leave 0 to 100 %", () => {
  expect(stepFollowChance(AT, 1)(song({ ...FOLLOW, chance_b: 0 }))).toBeNull();
  expect(stepFollowChance(AT, -1)(song({ ...FOLLOW, chance_a: 0 }))).toBeNull();
});

test("nothing is sent for a clip, an action or a target that is gone", () => {
  const gone = { track: 10, clip: 99 };
  expect(setFollowAction(gone, "next")(song())).toBeNull();
  expect(setFollowAction({ track: 99, clip: 50 }, "next")(song())).toBeNull();
  expect(setFollowAction(AT, "clip:99")(song())).toBeNull();
  expect(setFollowOther(AT, "clip:99")(song(FOLLOW))).toBeNull();
  for (const edit of [
    setFollowOther(AT, "any"),
    setFollowUnit(AT, "beats"),
    stepFollowCount(AT, 1),
    stepFollowChance(AT, 1),
  ]) {
    expect(edit(song())).toBeNull();
  }
});

test("the choices are the named moves and then the clips of the track", () => {
  const { options, labels } = deedChoices(withFollow());
  expect(options.slice(-3)).toEqual(["other", "clip:50", "clip:51"]);
  expect(labels["clip:51"]).toBe("→ 3 Fill");
  const follow: FollowAction = { ...FOLLOW, a: { type: "clip", clip: 51 } };
  expect([actionChoice(riff().launch.follow), actionChoice(follow), otherChoice(follow)]).toEqual([
    "none",
    "clip:51",
    "stop",
  ]);
  expect(chanceOf({ ...FOLLOW, chance_a: 1, chance_b: 2 })).toBe(33);
});

test.each<[string, FollowAction | undefined]>([
  ["", undefined],
  ["2 回ごとに 次へ 70% / 止める 30%", FOLLOW],
  ["2 小節ごとに → 3 Fill", { ...FOLLOW, chance_b: 0, unit: "bars", a: { type: "clip", clip: 51 } }],
  ["2 拍ごとに 止める", { ...FOLLOW, chance_a: 0, unit: "beats" }],
])("a slot says in words what its clip will do: %s", (words, follow) => {
  expect(followWords(withFollow(follow), riff(follow))).toBe(words);
});
