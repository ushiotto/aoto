import { expect, test } from "vitest";
import { bus, clip, project, track } from "../test/fixtures";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import { chosenTarget, mapSlot, mappables, MAPPED_OPERATIONS, pointing, unseenTargets } from "./mapTargets";
import { targetText } from "./mapWords";
import { OPERATIONS } from "./keymap";

const SEND = { to: 20, level_db: -6, pre: false };
const RACK = { ...rackOf(70, chainOfRack(71, [1004])), macros: [macroOf(90)] };
const SONG = project({ tracks: [track({ clips: [clip(), null], sends: [SEND], racks: [RACK] }), bus("return")] });

test("everything that can be mapped has its own name, a label, and an operation of the screen", () => {
  const all = mappables(SONG);
  const kinds = new Set(Array.from(all.values()).map(({ target }) => target.type));
  expect(Array.from(kinds).toSorted()).toEqual(Object.keys(MAPPED_OPERATIONS).toSorted());
  const known = new Set<string>(OPERATIONS.map(({ id }) => id));
  for (const operation of Object.values(MAPPED_OPERATIONS)) expect(known.has(operation), operation).toBe(true);
  for (const [name, { target, label }] of all) {
    expect(targetText(pointing(target))).toBe(name);
    expect(label.trim()).not.toBe("");
  }
});

test("a name is looked up in the project of the moment", () => {
  expect(chosenTarget(SONG, "clip_launch/id:10/id:2")).toEqual({
    type: "clip_launch",
    track: { id: 10 },
    scene: { id: 2 },
  });
  expect(mapSlot(10, 2)).toEqual({ "data-map": "clip_launch/id:10/id:2" });
  expect(chosenTarget(SONG, "send_level/id:10/id:20")).toEqual({
    type: "send_level",
    track: { id: 10 },
    to: { id: 20 },
  });
  expect(chosenTarget(project({ tracks: [] }), "send_level/id:10/id:20")).toBeNull();
  expect(chosenTarget(SONG, "device_param/id:10/id:1005/gain_db")).toEqual({
    type: "device_param",
    track: { id: 10 },
    device: { id: 1005 },
    param: "gain_db",
  });
});

test("returns have no clips and cannot be armed", () => {
  const names = Array.from(mappables(SONG).keys());
  expect(names.filter((name) => /^(?:clip_launch|track_stop|track_arm)\/id:20/u.test(name))).toEqual([]);
  expect(names).toContain("track_mute/id:20");
  expect(names).toContain("track_off/id:20");
});

test("audio tracks launch and stop their clips, but have nothing to arm", () => {
  const audio = { ...track({ clips: [null, null] }), role: "audio" as const };
  const names = Array.from(mappables(project({ tracks: [audio] })).keys());
  expect(names).toContain("clip_launch/id:10/id:2");
  expect(names).toContain("track_stop/id:10");
  expect(names).not.toContain("track_arm/id:10");
});

test("only what has no part on the screen is offered by name", () => {
  expect(unseenTargets(SONG).map(([name]) => name)).toEqual(["play_stop", "track_stop/id:10"]);
});

test("a macro is named by its id, on a track and on the master", () => {
  const master = { ...project().master, racks: [{ ...rackOf(80, chainOfRack(81, [1])), macros: [macroOf(95)] }] };
  const song = { ...SONG, master };
  expect(chosenTarget(song, "macro/id:10/id:90")).toEqual({ type: "macro", track: { id: 10 }, macro: { id: 90 } });
  expect(chosenTarget(song, "macro/master/id:95")).toEqual({ type: "macro", track: "master", macro: { id: 95 } });
  expect(chosenTarget(SONG, "macro/master/id:95")).toBeNull();
  // CLI からは、番号でも指せる。
  expect(targetText({ type: "macro", track: 1, macro: { rack: 1, macro: { id: 90 } } })).toBe("macro/1/1.id:90");
});
