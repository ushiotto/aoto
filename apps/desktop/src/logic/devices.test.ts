import { expect, test } from "vitest";
import { CHOICES, PARAMETERS } from "../parameters";
import { eqDevice, saturatorDevice } from "../test/deviceFixtures";
import { bus, devicesOf, fullChain, project, track } from "../test/fixtures";
import type { DeviceId, Project } from "../types";
import { descriptor } from "./chain";
import {
  arrived,
  choicesOf,
  EFFECT_KINDS,
  findDevice,
  insertDevice,
  latencyText,
  neighbourOf,
  moveDevice,
  openDevice,
  removeDevice,
  resetParam,
  rowsOf,
  setParam,
  shiftDevice,
  stepParam,
  toggleBypass,
  valueOf,
} from "./devices";

const { gain, drive, crush } = fullChain();
const { instrument } = devicesOf();
const eq = eqDevice();
const bass = track();
const song = project({ tracks: [bass, track({ id: 11 })] });
const without = (id: DeviceId): Project =>
  project({ tracks: [track({ devices: bass.devices.filter((device) => device.id !== id) })] });

test("every kind but the source can be added, in the order of the table", () => {
  expect(EFFECT_KINDS).toEqual(["drive", "crush", "filter", "gain", "eq", "saturator", "delay", "reverb"]);
});

test("without a source, the first effect can move and others can move before it", () => {
  const room = bus("return", { devices: [gain, drive] });
  const routed = project({ tracks: [room] });
  expect(shiftDevice(drive.id, -1)(routed)).toMatchObject({ track: { id: room.id }, position: 1 });
  expect(shiftDevice(gain.id, -1)(routed)).toBeNull();
  expect(moveDevice(gain.id, null)(routed)).toMatchObject({ position: 2 });
});

test("every parameter of the table is on exactly one row of its device", () => {
  const kinds = Array.from(new Set(PARAMETERS.map((parameter) => parameter.device)));
  const rows = kinds.flatMap((kind) => rowsOf(kind));
  const shown = [
    ...rows.map((row) => row.choice?.id).filter((id) => id !== undefined),
    ...rows.flatMap((row) => row.numbers).map((dial) => dial.param),
  ];
  expect(shown.toSorted()).toEqual(PARAMETERS.map((parameter) => parameter.id).toSorted());
});

test("the EQ has a row per band, with its switch and the short names of its values", () => {
  const rows = rowsOf("eq");
  expect(rows.map((row) => row.choice?.label)).toEqual([
    "Low cut",
    "Low shelf",
    "Bell 1",
    "Bell 2",
    "High shelf",
    "High cut",
  ]);
  expect(rows[0]?.numbers.map((dial) => dial.caption)).toEqual(["freq", "Q"]);
  expect(rows[2]?.numbers.map((dial) => dial.caption)).toEqual(["freq", "gain", "Q"]);
  expect(rows[2]?.numbers[1]?.label).toBe("Bell 1 gain");
  const saturator = rowsOf("saturator");
  expect(saturator[0]?.choice?.id).toBe("sat_shape");
  expect(saturator.flatMap((row) => row.numbers).map((dial) => dial.caption)).toEqual(["Drive", "Output", "Mix"]);
});

test("a value is read only from a device that has it", () => {
  expect(valueOf(gain, "gain_db")).toBe(0);
  expect(valueOf(eq, "eq_low_cut")).toBe("disabled");
  expect(valueOf(gain, "cutoff_hz")).toBeUndefined();
  expect(valueOf(gain, "distortion")).toBeUndefined();
  expect(choicesOf("sat_shape")).toEqual(CHOICES.sat_shape);
  expect(choicesOf("gain_db")).toEqual([]);
});

test("the delay is the engine's number, in frames and milliseconds; no delay says nothing", () => {
  expect(latencyText("saturator", 48_000)).toBe("遅れ 38 フレーム (0.79 ms)");
  expect(latencyText("saturator", 96_000)).toBe("遅れ 38 フレーム (0.40 ms)");
  expect(latencyText("eq", 48_000)).toBeNull();
});

test("the open device is the chosen one, or the first effect once that is gone", () => {
  expect(openDevice(bass.devices, gain.id)).toBe(bass.devices[4]);
  expect(openDevice(bass.devices, 999)).toBe(bass.devices[1]);
  expect(openDevice([instrument], null)).toBe(instrument);
  expect(openDevice([], null)).toBeUndefined();
});

test("a device that was added is found by its new id, wherever it is", () => {
  const before = bass.devices.map((device) => device.id);
  expect(arrived(before, bass.devices)).toBeUndefined();
  expect(arrived(before, [instrument, eq, gain])).toBe(eq);
});

test("a device is found with the track it is in now", () => {
  expect(findDevice(song, 1102)?.track.id).toBe(11);
  expect(findDevice(song, 5)).toBeNull();
});

test("setting, resetting and removing name the device by id", () => {
  const at = { track: { id: 10 }, device: { id: gain.id } };
  expect(setParam(bass, gain, "gain_db", 3)).toEqual({ type: "device_set_param", ...at, param: "gain_db", value: 3 });
  expect(resetParam(bass, gain, descriptor("gain_db"))).toMatchObject({ ...at, param: "gain_db", value: 0 });
  expect(resetParam(bass, eq, descriptor("eq_low_cut_hz"))).toMatchObject({ value: 80 });
  expect(resetParam(bass, eq, descriptor("eq_low_cut_q"))).toMatchObject({ value: 0.70710677 });
  expect(removeDevice(bass, gain)).toEqual({ type: "device_remove", ...at });
});

test("a step is taken from the value at the time it is sent", () => {
  const louder = project({ tracks: [track({ gain_db: 5 })] });
  expect(stepParam(gain.id, "gain_db", 1, false)(louder)).toMatchObject({ value: 6 });
  expect(stepParam(gain.id, "gain_db", 1, false)(project({ tracks: [track({ gain_db: 24 })] }))).toBeNull();
  expect(stepParam(gain.id, "gain_db", 1, false)(without(gain.id))).toBeNull();
});

test("a device goes to the end of the chain as it is when sent", () => {
  expect(insertDevice(bass, "eq")(song)).toEqual({
    type: "device_insert",
    track: { id: 10 },
    position: 6,
    kind: "eq",
  });
  expect(insertDevice(bass, "eq")(without(gain.id))).toMatchObject({ position: 5 });
  expect(insertDevice(bass, "eq")(project({ tracks: [] }))).toBeNull();
});

test("bypass flips what the device is when sent", () => {
  expect(toggleBypass(gain.id)(song)).toMatchObject({ type: "device_set_bypass", bypassed: true });
  const off = project({ tracks: [track({ devices: [instrument, { ...gain, bypassed: true }] })] });
  expect(toggleBypass(gain.id)(off)).toMatchObject({ bypassed: false });
  expect(toggleBypass(gain.id)(without(gain.id))).toBeNull();
});

test("a shift moves one place, never before the source or past the end", () => {
  expect(shiftDevice(crush.id, -1)(song)).toEqual({
    type: "device_move",
    track: { id: 10 },
    device: { id: crush.id },
    position: 2,
  });
  expect(shiftDevice(crush.id, 1)(song)).toMatchObject({ position: 4 });
  expect(shiftDevice(drive.id, -1)(song)).toBeNull();
  expect(shiftDevice(gain.id, 1)(song)).toBeNull();
  expect(shiftDevice(instrument.id, 1)(song)).toBeNull();
});

test("a move names the device by id and lands before the one it was dropped on", () => {
  // 音源, 歪み, クラッシャー, フィルター, 音量。
  expect(moveDevice(gain.id, drive.id)(song)).toMatchObject({ device: { id: gain.id }, position: 2 });
  expect(moveDevice(drive.id, gain.id)(song)).toMatchObject({ device: { id: drive.id }, position: 4 });
  expect(moveDevice(drive.id, null)(song)).toMatchObject({ position: 5 });
  expect(moveDevice(drive.id, crush.id)(song)).toBeNull();
  expect(moveDevice(gain.id, null)(song)).toBeNull();
  expect(moveDevice(gain.id, instrument.id)(song)).toBeNull();
  expect(moveDevice(gain.id, drive.id)(without(drive.id))).toBeNull();
  expect(moveDevice(gain.id, drive.id)(without(gain.id))).toBeNull();
});

test("the saturator fixture has every parameter of its kind", () => {
  const saturator = saturatorDevice();
  for (const { id } of PARAMETERS.filter((parameter) => parameter.device === "saturator")) {
    expect(valueOf(saturator, id), id).toBeDefined();
  }
});

test("the neighbour of a device is the one after it, or the one before the last", () => {
  const chain = fullChain();
  const devices = [chain.instrument, chain.drive, chain.crush];
  expect(neighbourOf(devices, chain.drive.id)).toBe(chain.crush.id);
  expect(neighbourOf(devices, chain.crush.id)).toBe(chain.drive.id);
  expect(neighbourOf(devices, 999)).toBeNull();
  expect(neighbourOf([chain.instrument], chain.instrument.id)).toBeNull();
});
