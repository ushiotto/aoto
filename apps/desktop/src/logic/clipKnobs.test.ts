import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { clip, project } from "../test/fixtures";
import { present } from "../test/present";
import type { AudioClip, Project } from "../types";
import { CLIP_KNOBS } from "./chain";
import { clipValue, clipValueIn, placeEdge, setClipValue, withClipValue } from "./clipKnobs";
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

test("a command that moves one value is read back as that value, exactly", () => {
  const from = song({ region: { start: 7, end: 40_001 }, loop_span: { start: 11, end: 30_003 } });
  for (const param of CLIP_KNOBS) {
    const value = 0.3;
    const command = setClipValue(found(from), param, value);
    const read = present(clipValueIn(command, from));
    expect(read).toMatchObject({ clip: 51, param });
    const moved = withClipValue(found(from).clip.audio, FRAMES, param, read.value);
    expect(moved, param).toEqual(withClipValue(found(from).clip.audio, FRAMES, param, value));
    expect(clipValue(moved, FRAMES, param)).toBe(read.value);
  }
});

test("what is not one value of an audio clip that is there is not read as one", () => {
  const both = { type: "clip_set_region", ...AT, start: 1, end: 2 } as const;
  expect(clipValueIn(both, song())).toBeNull();
  expect(clipValueIn({ ...both, start: 0 }, project())).toBeNull();
  expect(clipValueIn({ ...both, start: 0, scene: { clip: 52 } }, song())).toBeNull();
  expect(clipValueIn({ type: "clip_set_loop_enabled", ...AT, enabled: true }, song())).toBeNull();
});

test("the two edges of a range are different things to move", () => {
  expect([placeEdge("clip_region_start"), placeEdge("clip_loop_end"), placeEdge("clip_start")]).toEqual([
    ":start",
    ":end",
    "",
  ]);
});
