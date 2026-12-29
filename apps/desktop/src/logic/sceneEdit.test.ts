import { expect, test } from "vitest";
import { clip, project, track } from "../test/fixtures";
import * as edit from "./sceneEdit";

const [A, B, C] = [
  { id: 1, name: "A" },
  { id: 2, name: "B" },
  { id: 3, name: "C" },
];
const clips = [clip({ id: 50 }), null, clip({ id: 52 })];
const SONG = project({
  scenes: [A, B, C],
  tracks: [track({ clips }), track({ id: 11, clips: [clip({ id: 60 }), null, null] })],
});
const to = (position: number) => ({ type: "scene_move", scene: { id: 2 }, position });
const changed = () => {};

test("a typed name renames the scene, without the spaces around it; an empty or unchanged one is not sent", () => {
  expect(edit.renameScene(A, " Intro ")).toEqual({ type: "scene_rename", scene: { id: 1 }, name: "Intro" });
  expect(["", "  ", " A "].map((typed) => edit.renameScene(A, typed))).toEqual([null, null, null]);
});

test("a step moves a scene by one from where it is now, and does nothing at the ends", () => {
  expect([edit.nudgeScene(2, -1)(SONG), edit.nudgeScene(2, 1)(SONG)]).toEqual([to(1), to(3)]);
  expect([edit.nudgeScene(1, -1)(SONG), edit.nudgeScene(3, 1)(SONG), edit.nudgeScene(9, 1)(SONG)]).toEqual([
    null,
    null,
    null,
  ]);
});

test("a new scene goes right below, named like one that is added at the end", () => {
  expect(edit.insertBelow(1)(SONG)).toEqual({ type: "scene_insert", position: 2, name: "Scene 4" });
  expect(edit.insertBelow(9)(SONG)).toBeNull();
  expect(edit.duplicateScene(1)).toEqual({ type: "scene_duplicate", scene: { id: 1 } });
});

test("the neighbours of a scene", () => {
  expect([1, 2, 3, 9].map((id) => edit.sceneBelow(SONG, id))).toEqual([2, 3, null, null]);
  expect([1, 2, 3, 9].map((id) => edit.sceneAbove(SONG, id))).toEqual([null, 1, 2, null]);
});

test("the question before removing counts the clips that go along, and says when they changed", () => {
  expect(edit.rowOf(SONG, 1)).toBe("50 60");
  expect(edit.rowOf(SONG, 2)).toBe("");
  expect(edit.removeSceneAsk(SONG, A, false)).toEqual({
    text: "Remove (2)?",
    label: "シーン A と、クリップ 2 つ を消しますか",
    title: "このシーンを、クリップ 2 つごと消す (Undo で戻せる)",
  });
  expect(edit.removeSceneAsk(SONG, B, false).text).toBe("Remove?");
  const again = edit.removeSceneAsk(SONG, B, true);
  expect([again.text, again.label]).toEqual(["Now (0)?", "クリップが変わりました。シーン B を消しますか"]);
  expect(edit.removeScene(1, changed, {})).toEqual({
    confirmed: { type: "scene_remove", scene: { id: 1 } },
    changed,
  });
});
