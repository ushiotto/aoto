import { expect, test } from "vitest";
import { limiterDevice } from "../test/deviceFixtures";
import { CUTOFF, PAN, SEND, VOLUME } from "../test/laneFixtures";
import { present } from "../test/present";
import { lined, linedMaster } from "../test/songLineRole";
import { groupsOf, laneKey, partIn, pointingAt, storedIn, valueAt } from "./laneValues";
import { findLineHost } from "./lineHost";
import { targetText } from "./mapWords";

const song = linedMaster([], [limiterDevice()]);
const master = present(findLineHost(song, "master"));
const groups = groupsOf(song, master, (key) => key === laneKey(VOLUME));

test("a command points by ID", () => {
  expect(pointingAt(CUTOFF)).toEqual({ ...CUTOFF, device: { id: 1004 } });
  expect(pointingAt(SEND)).toEqual({ type: "send_level", to: { id: 20 } });
  expect(pointingAt(PAN)).toEqual(PAN);
  expect(pointingAt({ type: "macro", macro: 30 })).toEqual({ type: "macro", macro: { id: 30 } });
  expect(laneKey({ type: "macro", macro: 30 })).toBe("macro/id:30");
});

test("the master offers its volume and what its devices can move, and no pan and no send", () => {
  expect(groups[0]).toMatchObject({ label: "Master", options: [{ label: "音量", drawn: true }] });
  expect(groups[0]?.options).toHaveLength(1);
  expect(groups.slice(1).map(({ label }) => label)).toEqual(["1 Limiter"]);
  expect(groups[1]?.options.length).toBeGreaterThan(0);
});

test("a value of the master is found with what its knob says", () => {
  expect(valueAt(master, groups, laneKey(VOLUME))).toMatchObject({ target: VOLUME, name: "音量", stored: -1 });
  expect(valueAt(master, groups, laneKey(PAN))).toBeNull();
  expect(storedIn(master, PAN)).toBeUndefined();
  expect(storedIn(master, SEND)).toBeUndefined();
  expect(storedIn(present(lined().tracks[0]), PAN)).toBe(0);
});

test("a value has the name of its knob, also on the master", () => {
  expect(targetText(partIn(10, PAN))).toBe("track_mix/id:10/pan");
  expect(targetText(partIn("master", VOLUME))).toBe("master_volume");
  expect(targetText(partIn("master", { type: "device_param", device: 1009, param: "cutoff_hz" }))).toBe(
    "device_param/master/id:1009/cutoff_hz",
  );
});
