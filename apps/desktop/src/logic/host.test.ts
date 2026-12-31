import { expect, test } from "vitest";
import { limiterDevice } from "../test/deviceFixtures";
import { project, track, view } from "../test/fixtures";
import { steppedIn } from "../test/steps";
import { findDevice, insertDevice, moveDevice, removeDevice, setParam, shiftDevice, toggleBypass } from "./devices";
import { findHost, hostIdOf, hostsOf, masterOf, pointAt } from "./host";
import { findKnobs, withValues } from "./knobs";
import { chosenTarget, mappables } from "./mapTargets";
import { keyTargets } from "./routeTargets";

const LIMITER = limiterDevice();
const SECOND = limiterDevice({ id: 1010 });
const song = project({
  tracks: [track(), track({ id: 11, name: "Kick" })],
  master: { volume_db: 0, devices: [LIMITER, SECOND] },
});
const master = masterOf(song);
const ON_MASTER = { track: "master", device: { id: 1009 } } as const;

test("the master is the last owner of a chain, and is always there", () => {
  expect(hostsOf(song).map(({ id }) => id)).toEqual([10, 11, "master"]);
  expect(findHost(song, "master")?.devices).toEqual([LIMITER, SECOND]);
  expect(findHost(song, 11)?.name).toBe("Kick");
  expect(findHost(song, 12)).toBeUndefined();
  expect([pointAt("master"), pointAt(11)]).toEqual(["master", { id: 11 }]);
  expect([hostIdOf("master"), hostIdOf({ id: 11 })]).toEqual(["master", 11]);
});

test("the master carries its racks, as a track does", () => {
  const racks = [{ id: 70, chains: [] }];
  expect(masterOf({ ...song, master: { ...song.master, racks } }).racks).toEqual(racks);
  expect(master.racks).toEqual([]);
});

test("every device command is addressed to the master, with the same functions as for a track", () => {
  expect(findDevice(song, 1009)?.host.id).toBe("master");
  expect(insertDevice(master, "eq")(song)).toEqual({ type: "device_insert", track: "master", position: 3, kind: "eq" });
  expect(removeDevice(master, LIMITER)).toEqual({ type: "device_remove", ...ON_MASTER });
  expect(setParam(master, LIMITER, "lim_ceiling_db", -1)).toEqual({
    type: "device_set_param",
    ...ON_MASTER,
    param: "lim_ceiling_db",
    value: -1,
  });
  expect(toggleBypass(1009)(song)).toEqual({ type: "device_set_bypass", ...ON_MASTER, bypassed: true });
  // 音源がないので、先頭にも動かせる。
  expect(moveDevice(1010, 1009)(song)).toEqual({
    type: "device_move",
    track: "master",
    device: { id: 1010 },
    position: 1,
  });
  expect(shiftDevice(1009, -1)(song)).toBeNull();
});

test("a value on the master is read, stepped and drawn while it is still on its way", () => {
  expect(findKnobs(song, 1009)?.read("lim_input_db")).toBe(0);
  expect(steppedIn(song, 1009, "lim_input_db", 1)).toMatchObject({
    type: "device_set_param",
    ...ON_MASTER,
  });
  const turned = withValues(song, [{ owner: 1009, values: [{ param: "lim_input_db", value: 6 }] }]);
  expect(turned.master.devices).toEqual([{ ...LIMITER, lim_input_db: 6 }, SECOND]);
  expect(withValues(song, [{ owner: 1001, values: [] }]).master).toBe(song.master);
});

test("a control can be mapped to a device on the master", () => {
  const name = "device_param/master/id:1009/lim_ceiling_db";
  expect(mappables(song).get(name)?.label).toMatch(/^Master · 1 Limiter · /u);
  expect(chosenTarget(song, name)).toEqual({ type: "device_param", ...ON_MASTER, param: "lim_ceiling_db" });
});

test("any track can be the key of a compressor on the master", () => {
  expect(keyTargets(view({ project: song }), master, 1009).map(({ id }) => id)).toEqual([10, 11]);
});
