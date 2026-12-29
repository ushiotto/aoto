import { expect, test } from "vitest";
import { lined, linedMaster } from "../test/songLineRole";
import { VOLUME } from "../test/laneFixtures";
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

test("a host goes through the value of a list and back", () => {
  expect(lineHostsOf(lined()).map(({ id }) => hostIdFrom(String(id)))).toEqual([10, 11, 20, "master"]);
});
