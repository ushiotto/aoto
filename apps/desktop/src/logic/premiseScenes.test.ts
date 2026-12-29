import { expect, test } from "vitest";
import { clip, project, track } from "../test/fixtures";
import { holdsScene, isScene } from "./premiseScenes";

const A = { id: 1, name: "A" };
const B = { id: 2, name: "B" };
const song = (scenes: { id: number; name: string }[], ...ids: number[]) =>
  project({ scenes, tracks: [track({ clips: ids.map((id) => clip({ id })) })] });
const seen = song([A, B], 50, 51);
const turned = song([B, A], 51, 50);
const second = { id: 2 };

test("a place in the list counts only in the order that was seen", () => {
  const insert = { type: "scene_insert", position: 2, name: "C" } as const;
  const move = { type: "scene_move", scene: second, position: 1 } as const;
  expect(holdsScene(insert, { seen, now: seen })).toBe(true);
  expect(holdsScene(move, { seen, now: seen })).toBe(true);
  expect(holdsScene(insert, { seen, now: turned })).toBe(false);
  expect(holdsScene(move, { seen, now: turned })).toBe(false);
});

test("a scene is removed with the clips that were seen, wherever its row is now", () => {
  const remove = { type: "scene_remove", scene: second } as const;
  expect(holdsScene(remove, { seen, now: turned })).toBe(true);
  expect(holdsScene(remove, { seen, now: song([A, B], 50, 52) })).toBe(false);
  expect(holdsScene(remove, { seen, now: song([A], 50) })).toBe(false);
});

test("a name and a copy only need the scene to be there", () => {
  const rename = { type: "scene_rename", scene: second, name: "x" } as const;
  const duplicate = { type: "scene_duplicate", scene: second } as const;
  expect(holdsScene(rename, { seen, now: turned })).toBe(true);
  expect(holdsScene(duplicate, { seen, now: turned })).toBe(true);
  expect(holdsScene(rename, { seen, now: song([A], 50) })).toBe(false);
  expect(isScene(rename)).toBe(true);
  expect(isScene({ type: "undo" })).toBe(false);
  expect(holdsScene({ type: "scene_launch", scene: second }, { seen, now: song([A], 50) })).toBe(false);
  expect(holdsScene({ type: "scene_add", name: "C" }, { seen, now: turned })).toBe(true);
});
