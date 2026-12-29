import { expect, test } from "vitest";
import { project, view } from "../test/fixtures";
import type { RowState, SceneFollow } from "../types";
import {
  choiceOf,
  clearSceneFollow,
  rowPhase,
  sceneChoices,
  sceneFollowWords,
  setSceneAction,
  setSceneOther,
  setSceneUnit,
  stepSceneChance,
  stepSceneCount,
} from "./sceneFollow";

const FOLLOW: SceneFollow = {
  count: 8,
  unit: "bars",
  a: { type: "scene", scene: 2 },
  chance_a: 70,
  b: { type: "stop" },
  chance_b: 30,
};
const song = (follow?: SceneFollow) =>
  project({
    scenes: [
      { id: 1, name: "Intro", ...(follow && { follow }) },
      { id: 2, name: "Drop" },
    ],
  });
const SET = { type: "scene_set_follow", scene: { id: 1 }, ...FOLLOW, a: { type: "scene", scene: { id: 2 } } };

test("choosing what to do starts an action of every four bars, always A", () => {
  expect(setSceneAction(1, "next")(song())).toEqual({
    type: "scene_set_follow",
    scene: { id: 1 },
    count: 4,
    unit: "bars",
    a: { type: "next" },
    chance_a: 100,
    b: { type: "nothing" },
    chance_b: 0,
  });
  expect(clearSceneFollow(1)).toEqual({ type: "scene_clear_follow", scene: { id: 1 } });
});

test("each part is changed alone, from the values that are there when it is sent", () => {
  const now = song(FOLLOW);
  expect(setSceneAction(1, "any")(now)).toEqual({ ...SET, a: { type: "any" } });
  expect(setSceneOther(1, "scene:1")(now)).toEqual({ ...SET, b: { type: "scene", scene: { id: 1 } } });
  expect(setSceneUnit(1, "beats")(now)).toEqual({ ...SET, unit: "beats" });
  expect(stepSceneCount(1, 1)(now)).toEqual({ ...SET, count: 9 });
  expect(stepSceneCount(1, -1)(song({ ...FOLLOW, count: 1 }))).toBeNull();
  expect(stepSceneChance(1, 1)(now)).toEqual({ ...SET, chance_a: 80, chance_b: 20 });
});

test("nothing is sent for a scene, an action or a target that is gone", () => {
  expect(setSceneAction(9, "next")(song())).toBeNull();
  expect(stepSceneCount(1, 1)(song())).toBeNull();
  expect(setSceneAction(1, "scene:9")(song(FOLLOW))).toBeNull();
  expect(setSceneOther(1, "scene:9")(song(FOLLOW))).toBeNull();
});

test("the choices name the scenes with their numbers, and the words say what will happen", () => {
  const now = song(FOLLOW);
  const { options, labels } = sceneChoices(now);
  expect(options.slice(-2)).toEqual(["scene:1", "scene:2"]);
  expect(labels["scene:2"]).toBe("→ 2 Drop");
  expect(choiceOf(FOLLOW.a)).toBe("scene:2");
  expect(now.scenes.map((scene) => sceneFollowWords(now, scene))).toEqual([
    "8 小節ごとに → 2 Drop 70% / 止める 30%",
    "",
  ]);
});

test("a row shows whether it runs or waits, and running wins", () => {
  const row = (scene: number, phase: RowState["phase"]): RowState => ({ scene, phase, origin: null, target: null });
  const shown = view({});
  const playhead = { ...shown.playhead, rows: [row(1, "playing"), row(1, "queued"), row(2, "queued")] };
  expect([1, 2, 3].map((id) => rowPhase({ playhead }, id))).toEqual(["playing", "queued", null]);
  expect(rowPhase(shown, 1)).toBeNull();
});
