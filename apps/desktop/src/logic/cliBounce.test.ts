import { expect, test } from "vitest";
import { bouncePlaces, bounceWords } from "./cliBounce";

test("the song and a clip are written with what was chosen, and nothing more", () => {
  const song = { track: { id: 7 }, what: { type: "song" }, replace: false } as const;
  expect([bouncePlaces(song), bounceWords(song)]).toEqual([["id:7"], ["--song"]]);
  const clip = {
    track: 2,
    what: { type: "clip", scene: 1, turns: 4, settled: true },
    replace: true,
    sample_rate: 44100,
  } as const;
  expect([bouncePlaces(clip), bounceWords(clip)]).toEqual([
    ["2", "1"],
    ["--turns=4", "--settled", "--replace", "--sample-rate=44100"],
  ]);
  expect(bounceWords({ ...clip, what: { ...clip.what, settled: false }, replace: false })).toEqual([
    "--turns=4",
    "--sample-rate=44100",
  ]);
});
