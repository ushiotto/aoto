import { knownClips } from "./clips";
import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { dropScene, hoverScene, inOrder, orderOf, type SceneDrag } from "./sceneDrag";

const song = (...ids: number[]) => project({ scenes: ids.map((id) => ({ id, name: `S${id}` })), tracks: [] });
const SONG = song(1, 2, 3, 4);
const ROWS = [1, 2, 3, 4].map((scene, at) => ({ scene, top: at * 10, bottom: at * 10 + 10 }));
const HELD: SceneDrag = { scene: 2, order: orderOf(SONG), before: null };
const at = (y: number) => hoverScene(HELD, y, ROWS);
const to = (position: number) => ({ type: "scene_move", scene: { id: 2 }, position });

test("a row lands before the row whose upper half is under the pointer, and stays in its own place", () => {
  expect([0, 4, 6, 12, 17, 24].map((y) => at(y).before)).toEqual([1, 1, null, null, null, null]);
  expect([26, 34, 36, 99].map((y) => at(y).before)).toEqual([4, 4, "end", "end"]);
});

test("letting go shows the new order and sends the place counted without the row itself", () => {
  const dropped = [0, 30, 99].map((y) => dropScene(at(y)));
  expect(dropped.map((one) => one?.to)).toEqual([
    [2, 1, 3, 4],
    [1, 3, 2, 4],
    [1, 3, 4, 2],
  ]);
  expect(dropped.map((one) => one?.move(SONG))).toEqual([to(1), to(3), to(4)]);
  expect(dropScene(HELD)).toBeNull();
});

test("nothing is sent when the order is another one by then", () => {
  expect(dropScene(at(0))?.move(song(1, 2, 3))).toBeNull();
});

test("the clips of every track go with their scene, and a return without slots stays without", () => {
  const clips = [clip({ id: 50 }), null, clip({ id: 52 })];
  const scenes = song(1, 2, 3).scenes;
  const shown = view({ project: project({ scenes, tracks: [track({ clips }), track({ id: 11, clips: [] })] }) });
  const turned = inOrder(shown, [3, 1, 2]).project;
  expect(orderOf(turned)).toEqual([3, 1, 2]);
  expect(turned.tracks.map((own) => knownClips(own).map((one) => one?.id))).toEqual([[52, 50, undefined], []]);
  expect(inOrder(shown, [1, 2, 3])).toBe(shown);
});
