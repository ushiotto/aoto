import { expect, test } from "vitest";
import { eqDevice, saturatorDevice } from "../test/deviceFixtures";
import { bus, fullChain, project, track } from "../test/fixtures";
import { findKnobs, parseOwner, resetKnob, sendKey, stepKnob, valuesIn, withValues } from "./knobs";

const { gain } = fullChain();
const room = bus("return");
const hall = bus("return", { id: 21, name: "Hall" });
const devices = [gain, eqDevice(), saturatorDevice()];
const sends = [
  { to: 20, level_db: -6, pre: false },
  { to: 21, level_db: 6, pre: true },
];
const song = project({ tracks: [track({ devices, sends }), track({ id: 11 }), room, hall] });
const SEND = sendKey(10, 20);
const setSend = { type: "send_set", track: { id: 10 }, to: { id: 20 }, level_db: -3 } as const;
const setDrive = { type: "device_set_param", track: { id: 10 }, device: { id: 1007 }, param: "sat_drive_db" } as const;

test("the name of a device or a send survives being written in an attribute", () => {
  expect(parseOwner("1007")).toBe(1007);
  expect(parseOwner(SEND)).toBe(SEND);
  for (const other of ["", "send:10", "send:10:x", "10:20", "note 1007"]) expect(parseOwner(other)).toBeNull();
});

test("a device and a send are read and written the same way, by id", () => {
  const send = findKnobs(song, SEND);
  expect(send?.read("level_db")).toBe(-6);
  expect(send?.read("gain_db")).toBeUndefined();
  expect(send?.set("level_db", -3)).toEqual(setSend);
  const device = findKnobs(song, gain.id);
  expect(device?.read("gain_db")).toBe(0);
  expect(device?.read("level_db")).toBeUndefined();
  expect(device?.set("gain_db", 3)).toMatchObject({ type: "device_set_param", device: { id: gain.id }, value: 3 });
  for (const gone of [sendKey(11, 20), sendKey(20, 10), 999]) expect(findKnobs(song, gone)).toBeNull();
});

test("only numbers of one owner are values of a dial", () => {
  expect(valuesIn([{ ...setDrive, value: 3 }], song)).toEqual({
    owner: 1007,
    values: [{ param: "sat_drive_db", value: 3 }],
  });
  expect(valuesIn([setSend], song)).toEqual({ owner: SEND, values: [{ param: "level_db", value: -3 }] });
  expect(valuesIn([], song)).toBeNull();
  expect(valuesIn([{ type: "undo" }], song)).toBeNull();
  expect(valuesIn([{ ...setDrive, param: "sat_shape", value: "diode" }], song)).toBeNull();
  const drive = { ...setDrive, value: 3 };
  expect(valuesIn([drive, { ...drive, device: { id: 1006 } }], song)).toBeNull();
  expect(valuesIn([drive, setSend], song)).toBeNull();
});

test("a send_set to a return the track does not send to yet is not a value: it adds the send", () => {
  expect(valuesIn([{ ...setSend, track: { id: 11 } }], song)).toBeNull();
});

test("values are laid over the devices and sends they belong to, the newest last", () => {
  const shown = withValues(song, [
    { owner: SEND, values: [{ param: "level_db", value: -3 }] },
    { owner: 1007, values: [{ param: "sat_drive_db", value: 9 }] },
    { owner: SEND, values: [{ param: "level_db", value: -1 }] },
  ]);
  expect(shown.tracks[0]?.sends).toEqual([
    { to: 20, level_db: -1, pre: false },
    { to: 21, level_db: 6, pre: true },
  ]);
  expect(shown.tracks[0]?.devices).toEqual([gain, eqDevice(), saturatorDevice({ sat_drive_db: 9 })]);
  // 触れていないトラックは、同じもの。
  expect(shown.tracks[1]).toBe(song.tracks[1]);
  expect(withValues(song, [])).toBe(song);
});

test("a step is taken from the value at the time it is sent, and stops at the ends", () => {
  expect(stepKnob(SEND, "level_db", 1, false)(song)).toMatchObject({ level_db: -5 });
  expect(stepKnob(SEND, "level_db", -1, true)(song)).toMatchObject({ level_db: -6.1 });
  expect(stepKnob(sendKey(10, 21), "level_db", 1, false)(song)).toBeNull();
  expect(stepKnob(sendKey(11, 20), "level_db", 1, false)(song)).toBeNull();
  expect(stepKnob(gain.id, "gain_db", 1, false)(song)).toMatchObject({ value: 1 });
  const loudest = project({ tracks: [track({ gain_db: 24 })] });
  expect(stepKnob(gain.id, "gain_db", 1, false)(loudest)).toBeNull();
});

test("resetting gives the value a new device or send has", () => {
  expect(resetKnob(SEND, "level_db")(song)).toMatchObject({ type: "send_set", level_db: 0 });
  expect(resetKnob(1006, "eq_low_cut_hz")(song)).toMatchObject({ value: 80 });
  expect(resetKnob(1006, "eq_low_cut_q")(song)).toMatchObject({ value: 0.70710677 });
  // 数でない値と、もう無いもの。
  expect(resetKnob(1006, "eq_low_cut")(song)).toBeNull();
  expect(resetKnob(sendKey(11, 20), "level_db")(song)).toBeNull();
});
