import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { PAD_LIMITS } from "../parameters";
import { drumTrack, padOn } from "../test/padFixture";
import { drumsOf, isPlaceThere, landingOn, padAttribute, padTarget, parsePad } from "./foundPads";

const KIT = drumTrack([padOn(1, 36, null, { name: "Kick" })]);
const SONG = project({ tracks: [KIT, track({ id: 11 })] });
const KICK = { track: 10, note: 36, pad: 1 };
const FREE = { track: 10, note: 37, pad: null };

test("the name of a cell reads back to the same cell, and nothing else reads", () => {
  for (const place of [KICK, FREE]) expect(parsePad(padAttribute(place)["data-pad"])).toEqual(place);
  expect([parsePad(null), parsePad("10"), parsePad("10/36/1/2"), parsePad("x/36")]).toEqual([null, null, null, null]);
});

test("only the chosen track of drums shows its pads", () => {
  expect(drumsOf(SONG, { track: 10 })).toEqual(SONG.tracks[0]);
  expect([drumsOf(SONG, { track: 11 }), drumsOf(SONG, { track: 99 }), drumsOf(SONG, null)]).toEqual([null, null, null]);
});

test("a cell with a pad takes the sound for that pad, an empty one makes a pad on its note", () => {
  expect(padTarget(SONG, KICK)).toMatchObject({
    label: "Drums › C1 Kick",
    into: { type: "pad", track: { id: 10 }, pad: { id: 1 } },
  });
  expect(padTarget(SONG, FREE)).toMatchObject({
    label: "Drums › C#1 の新しいパッド",
    into: { type: "new_pad", track: { id: 10 }, note: 37 },
  });
});

test("a cell that is no longer what was shown is no target", () => {
  const gone = [
    { ...KICK, note: 38 },
    { ...KICK, pad: 9 },
    { ...FREE, note: 36 },
    { ...KICK, track: 11 },
  ];
  expect(gone.map((place) => isPlaceThere(SONG, place))).toEqual([false, false, false, false]);
  expect(gone.map((place) => padTarget(SONG, place))).toEqual([null, null, null, null]);
});

test("a full kit takes no new pad, but another sound for one it has", () => {
  const full = project({
    tracks: [drumTrack(Array.from({ length: PAD_LIMITS.pads }, (_, at) => padOn(at + 1, at, null)))],
  });
  expect(padTarget(full, { track: 10, note: 100, pad: null })).toBeNull();
  expect(padTarget(full, { track: 10, note: 0, pad: 1 })).not.toBeNull();
});

test("the mark is on the cell below the pointer only", () => {
  const landing = { place: KICK, isRefused: false };
  expect(landingOn(landing, 10, 36)).toBe("landing");
  expect(landingOn({ ...landing, isRefused: true }, 10, 36)).toBe("refused");
  expect([landingOn(landing, 10, 37), landingOn(landing, 11, 36), landingOn(null, 10, 36)]).toEqual([null, null, null]);
});
