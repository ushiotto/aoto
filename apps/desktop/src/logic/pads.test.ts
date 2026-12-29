import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { asset } from "../test/samplerFixture";
import {
  clearPads,
  findPad,
  isDrums,
  padSound,
  padsOf,
  playPad,
  removePad,
  renamePad,
  setPadKeys,
  setPadSample,
} from "./pads";

const OWN = padOn(3, 36, 70);
const DRUMS = drumTrack([OWN, padOn(4, 38, null)]);
const SONG = project({ tracks: [track({ id: 9 }), DRUMS], assets: [asset(70, "kick.wav", "aa")] });

test("a pad is found with its track, and has a sound only with a file", () => {
  expect(findPad(SONG, 3)).toEqual({ track: DRUMS, pad: OWN });
  expect(findPad(SONG, 99)).toBeNull();
  expect([padSound(SONG, 3), padSound(SONG, 4), padSound(SONG, 99)]).toEqual(["pad:3 70 aa", null, null]);
  expect([isDrums(DRUMS), isDrums(drumTrack([OWN], "sampler")), isDrums(track())]).toEqual([true, false, false]);
  expect(padsOf(track())).toEqual([]);
});

test("every edit points at the track and the pad by id", () => {
  const at = { track: { id: 10 }, pad: { id: 3 } };
  expect(removePad(DRUMS, OWN)).toEqual({ type: "pad_remove", ...at });
  expect(renamePad(DRUMS, OWN, "Kick")).toEqual({ type: "pad_rename", ...at, name: "Kick" });
  expect(setPadSample(DRUMS, OWN, null)).toEqual({ type: "pad_set_sample", ...at, asset: null });
  expect(setPadSample(DRUMS, OWN, asset(70, "kick.wav"))).toMatchObject({ asset: { id: 70 } });
  expect(setPadKeys(DRUMS, OWN, { note: 40, low: 1, high: 64 })).toEqual({
    type: "pad_set_keys",
    ...at,
    note: 40,
    low: 1,
    high: 64,
  });
  expect(clearPads(DRUMS)).toEqual({ type: "pads_clear", track: { id: 10 } });
});

test("hearing a pad names the document, so that another one is never played", () => {
  const { document } = view();
  expect(playPad({ document }, DRUMS, OWN)).toEqual({
    op: "pad_play",
    track: { id: 10 },
    pad: { id: 3 },
    velocity: 100,
    expected_document: document,
  });
});
