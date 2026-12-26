import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { clip, project } from "../test/fixtures";
import { present } from "../test/present";
import type { AudioClip, Project } from "../types";
import { CLIP_KNOBS } from "./chain";
import { mendsPlace, placeEdge, setClipValue, withClipValue } from "./clipKnobs";
import { soundClipIn } from "./clips";

const FRAMES = 48_000;
const audio = (change: Partial<AudioClip> = {}): AudioClip => ({ ...audioClip({ id: 51 }).audio, ...change });
const song = (change: Partial<AudioClip> = {}): Project =>
  project({ tracks: [loops([{ ...audioClip({ id: 51 }), audio: audio(change) }, clip({ id: 52 })])], assets: [BREAK] });
const found = (from: Project) => present(soundClipIn(from, 51));
const AT = { track: { id: 90 }, scene: { clip: 51 } };

test("moving one edge sends the whole range, with the other edge as it is", () => {
  const from = song({ region: { start: 100, end: 40_000 }, loop_span: { start: 200, end: 30_000 } });
  const set = (param: (typeof CLIP_KNOBS)[number], value: number) => setClipValue(found(from), param, value);
  expect(set("clip_region_start", 0.5)).toEqual({ type: "clip_set_region", ...AT, start: 24_000, end: 40_000 });
  expect(set("clip_region_end", 0.5)).toEqual({ type: "clip_set_region", ...AT, start: 100, end: 24_000 });
  expect(set("clip_loop_start", 0.25)).toEqual({ type: "clip_set_loop", ...AT, start: 12_000, end: 30_000 });
  expect(set("clip_loop_end", 0.25)).toEqual({ type: "clip_set_loop", ...AT, start: 200, end: 12_000 });
  expect(set("clip_start", 0.25)).toEqual({ type: "clip_set_start", ...AT, frame: 12_000 });
  expect(set("clip_fine", -20)).toEqual({ type: "clip_set_sound", ...AT, param: "fine", value: -20 });
});

test("an edge stops one frame before the other, and nothing leaves the file", () => {
  const from = audio({ region: { start: 100, end: 200 } });
  const move = (param: "clip_region_start" | "clip_region_end" | "clip_start", value: number) =>
    withClipValue(from, FRAMES, param, value);
  expect(move("clip_region_start", 0.9).region).toEqual({ start: 199, end: 200 });
  expect(move("clip_region_end", 0).region).toEqual({ start: 100, end: 101 });
  expect(move("clip_region_end", 1).region).toEqual({ start: 100, end: FRAMES });
  // 始まりは、ファイルの中のフレーム: 長さちょうどは、もう外。
  expect(move("clip_start", 1).start).toBe(FRAMES - 1);
});

test("a range left outside by a shorter file can be brought back by either edge", () => {
  const outside = audio({ region: { start: 50_000, end: 60_000 } });
  expect(withClipValue(outside, FRAMES, "clip_region_start", 0.5).region).toEqual({ start: 24_000, end: FRAMES });
  expect(withClipValue(outside, FRAMES, "clip_region_end", 1).region).toEqual({ start: FRAMES - 1, end: FRAMES });
});

test("only a place in a range that sticks out of the file mends more than itself", () => {
  const mending = (change: Partial<AudioClip>) =>
    CLIP_KNOBS.filter((param) => mendsPlace(audio(change), FRAMES, param)).toSorted();
  expect(mending({ region: { start: 7, end: 40_001 }, loop_span: { start: 11, end: FRAMES } })).toEqual([]);
  expect(mending({ region: { start: 7, end: FRAMES + 1 } })).toEqual(["clip_region_end", "clip_region_start"]);
  expect(mending({ loop_span: { start: 7, end: FRAMES + 1 } })).toEqual(["clip_loop_end", "clip_loop_start"]);
  expect(mending({ region: { start: 0, end: FRAMES }, start: FRAMES })).toEqual(["clip_start"]);
});

test("the two edges of a range are different things to move", () => {
  expect([placeEdge("clip_region_start"), placeEdge("clip_loop_end"), placeEdge("clip_start")]).toEqual([
    ":start",
    ":end",
    "",
  ]);
});
