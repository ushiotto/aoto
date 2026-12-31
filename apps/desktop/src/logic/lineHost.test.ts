import { expect, test } from "vitest";
import { lined, linedMaster } from "../test/songLineRole";
import { VOLUME } from "../test/laneFixtures";
import { lfo } from "../test/lfoFixtures";
import { findLineHost, hostIdFrom, lineHostsOf } from "./lineHost";

test("every track, return and group can have lines, and the master is the last", () => {
  expect(lineHostsOf(lined()).map(({ name }) => name)).toEqual(["Bass", "Lead", "Room", "Master"]);
});

test("the master has a volume, devices and lines, and nothing else a line could move", () => {
  const song = linedMaster([{ target: VOLUME, points: [{ beat: 0, value: -3, shape: "linear" }] }]);
  const master = findLineHost(song, "master");
  expect(master).toMatchObject({ strip: { volume_db: -1 }, sends: [], lines: [{ target: VOLUME, points: 1 }] });
  expect(master?.strip.pan).toBeUndefined();
  expect(master?.devices).toBe(song.master.devices);
  expect(findLineHost(song, 99)).toBeUndefined();
  expect(findLineHost(song, null)).toBeUndefined();
});

test("the LFOs of the master are its own, and none when the project names none", () => {
  const song = lined();
  expect(findLineHost(song, "master")?.lfos).toEqual([]);
  const swaying = { ...song, master: { ...song.master, lfos: [lfo()] } };
  expect(findLineHost(swaying, "master")?.lfos).toEqual([lfo()]);
});

test("a host goes through the value of a list and back", () => {
  expect(lineHostsOf(lined()).map(({ id }) => hostIdFrom(String(id)))).toEqual([10, 11, 20, "master"]);
});
