import { expect, test } from "vitest";
import { project } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { asset } from "../test/samplerFixture";
import type { Pad } from "../types";
import { gestureTarget } from "./gesture";
import { holding, stillOn } from "./held";
import { findKnobs, isThere, valuesIn, withValues } from "./knobs";
import { padKey, padOwner, parseOwner } from "./owner";
import { findPad, setPadParam } from "./pads";

const song = (...pads: Pad[]) =>
  project({ tracks: [drumTrack(pads)], assets: [asset(70, "kick.wav"), asset(71, "snare.wav")] });
const SONG = song(padOn(1, 36, 70, { pad_pan: 0.25 }), padOn(2, 38, 71));
const owner = padKey(1);

test("the knobs of a pad read and set that pad, not the source of the track", () => {
  const knobs = findKnobs(SONG, owner);
  expect([knobs?.read("pad_pan"), knobs?.read("smp_mode"), knobs?.read("level_db")]).toEqual([
    0.25,
    undefined,
    undefined,
  ]);
  const command = setPadParam({ id: 10 }, { id: 1 }, "pad_pan", 0.5);
  expect(knobs?.set("pad_pan", 0.5)).toEqual(command);
  expect(valuesIn([command], SONG)).toEqual({ owner, values: [{ param: "pad_pan", value: 0.5 }] });
  expect(gestureTarget(command)).toBe("param:pad:1:pad_pan");
  expect(() => knobs?.set("level_db", 0)).toThrow("level_db");
  expect([isThere(SONG, owner), isThere(song(), owner)]).toEqual([true, false]);
});

test("a turned value is seen on that pad alone", () => {
  const turned = withValues(SONG, [{ owner, values: [{ param: "smp_gain_db", value: -6 }] }]);
  expect([findPad(turned, 1)?.pad.smp_gain_db, findPad(turned, 2)?.pad.smp_gain_db]).toEqual([-6, 0]);
  expect(turned.tracks[0]?.devices).toBe(SONG.tracks[0]?.devices);
  expect(withValues(SONG, [{ owner: 1001, values: [] }]).tracks[0]?.pads).toBe(SONG.tracks[0]?.pads);
});

test("a place grabbed in one sound is not put into another, a level is", () => {
  const held = holding(SONG, owner);
  const other = song(padOn(1, 36, 71));
  expect([stillOn(held, ["smp_start"], SONG), stillOn(held, ["smp_start"], other)]).toEqual([true, false]);
  expect(stillOn(held, ["pad_pan"], other)).toBe(true);
});

test("the name of a pad is read back", () => {
  expect([parseOwner("pad:12"), padOwner("pad:12"), padOwner(12), padOwner("clip:12")]).toEqual([
    "pad:12",
    12,
    null,
    null,
  ]);
});
