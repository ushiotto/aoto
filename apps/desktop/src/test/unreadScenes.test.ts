// スロットの分からないトラックがあるあいだの、シーンの行の操作: 知らないクリップを巻き込まない。選択を、当てずっぽうで動かさない。
import { expect, test } from "vitest";
import { landedAt } from "../logic/clipMoves";
import { clipsInRow } from "../logic/clips";
import { holdsScene } from "../logic/premiseScenes";
import { removeSceneAsk, rowOf } from "../logic/sceneEdit";
import { sceneToSong, whyNotPut } from "../logic/songPut";
import type { Request } from "../types";
import { view } from "./fixtures";
import { DROP, HALF, INTRO, SONG, unread } from "./unreadSlots";

test("the clips of a row are all known or none of them", () => {
  expect(clipsInRow(SONG, 1)?.map(({ id }) => id)).toEqual([50, 52, 51]);
  expect(clipsInRow(SONG, 2)?.map(({ id }) => id)).toEqual([53]);
  expect(clipsInRow(HALF, 1)).toBeNull();
});

test("a scene is not removed on what is not known, neither then nor now", () => {
  const remove = { type: "scene_remove", scene: { id: 2 } } as const;
  expect(holdsScene(remove, { seen: SONG, now: SONG })).toBe(true);
  for (const [seen, now] of [
    [HALF, SONG],
    [SONG, HALF],
    [HALF, HALF],
  ] as const)
    expect(holdsScene(remove, { seen, now })).toBe(false);
  expect(removeSceneAsk(HALF, DROP, false).label).toContain("まだ読んでいます");
  expect(rowOf(HALF, 2)).not.toBe(rowOf(SONG, 2));
  // ほかのことは、行のクリップによらない。
  expect(holdsScene({ type: "scene_rename", scene: { id: 2 }, name: "A" }, { seen: HALF, now: HALF })).toBe(true);
});

test("a row is not laid down in the song in part, and the reason is not that it is empty", () => {
  expect([whyNotPut(SONG, INTRO), whyNotPut(HALF, INTRO)]).toEqual([null, "このシーンのクリップを、まだ読んでいます"]);
  expect(whyNotPut(unread(SONG, 10), DROP)).toContain("まだ読んでいます");
  expect(sceneToSong(INTRO)(SONG)).toMatchObject({ type: "arrange_scene" });
  expect(sceneToSong(INTRO)(HALF)).toBeNull();
});

test("the newest clip is not guessed: the choice stays where it is", () => {
  const command = { type: "clip_duplicate", track: { id: 11 }, scene: { clip: 52 } } as const;
  const request: Request = { op: "dispatch", command };
  expect(landedAt(request, view({ project: SONG }))).toEqual({ track: 11, scene: 2 });
  expect(landedAt(request, view({ project: HALF }))).toBeNull();
});
