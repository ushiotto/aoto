import { expect, test } from "vitest";
import { CHOICES, PARAMETERS } from "../parameters";
import { chordDevice, eqDevice, saturatorDevice, scaleDevice } from "../test/deviceFixtures";
import { bus, devicesOf, fullChain, project, track } from "../test/fixtures";
import type { DeviceId, Project } from "../types";
import {
  arrived,
  choicesOf,
  EFFECT_KINDS,
  findDevice,
  insertDevice,
  kindsFor,
  latencyText,
  moveDevice,
  NOTE_KINDS,
  openDevice,
  removeDevice,
  rowsOf,
  setParam,
  shiftDevice,
  toggleBypass,
  valueOf,
} from "./devices";
import { masterOf } from "./host";

const { gain, drive, crush } = fullChain();
const { instrument } = devicesOf();
const eq = eqDevice();
const bass = track();
const song = project({ tracks: [bass, track({ id: 11 })] });
const without = (id: DeviceId): Project =>
  project({ tracks: [track({ devices: bass.devices.filter((device) => device.id !== id) })] });

test("every kind but the source can be added, the notes' before it and the effects after it", () => {
  expect(NOTE_KINDS).toEqual(["scale", "chord", "arpeggiator"]);
  expect(kindsFor(bass).map(({ kinds }) => kinds)).toEqual([NOTE_KINDS, EFFECT_KINDS]);
  expect(kindsFor(bus("return")).map(({ kinds }) => kinds)).toEqual([EFFECT_KINDS]);
  expect(kindsFor(masterOf(song)).map(({ kinds }) => kinds)).toEqual([EFFECT_KINDS]);
  expect(EFFECT_KINDS).toEqual([
    "drive",
    "crush",
    "filter",
    "gain",
    "eq",
    "saturator",
    "delay",
    "reverb",
    "chorus",
    "compressor",
    "limiter",
  ]);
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
  const fm = rowsOf({ kind: "instrument", instrument: "fm" });
  // サンプラーと FM の両方に出るもの (音量の包絡) は、サンプラーのほうで 1 度だけ数える。
  const rows = [
    ...kinds.flatMap((kind) => rowsOf({ kind, instrument: "sampler" })),
    ...fm.filter(({ key }) => key.startsWith("fm_")),
  ];
  const shown = [
    ...rows.map((row) => row.choice?.id).filter((id) => id !== undefined),
    ...rows.flatMap((row) => row.numbers).map((dial) => dial.param),
  ];
  // ドラムのパッドだけが持つものは、デバイスの行に出ない。
  const own = PARAMETERS.filter(({ pads }) => pads !== "only");
  expect(own.length).toBeLessThan(PARAMETERS.length);
  expect(shown.toSorted()).toEqual(own.map((parameter) => parameter.id).toSorted());
});

test("the sampler's values are shown only while the source is the sampler, the loop's on one row", () => {
  expect(rowsOf({ kind: "instrument", instrument: "saw" }).map((row) => row.key)).toEqual(["instrument"]);
  const loop = rowsOf({ kind: "instrument", instrument: "sampler" }).find((row) => row.key === "smp_loop");
  expect(loop?.numbers.map((dial) => dial.caption)).toEqual(["start", "end", "fade"]);
});

test("the EQ has a row per band, with its switch and the short names of its values", () => {
  const rows = rowsOf({ kind: "eq" });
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
  const saturator = rowsOf({ kind: "saturator" });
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
  expect(latencyText("compressor", 44_100)).toBe("遅れ 67 フレーム (1.52 ms)");
  expect(latencyText("limiter", 192_000)).toBe("遅れ 288 フレーム (1.50 ms)");
  expect(latencyText("compressor", 48_000, 38)).toBe("遅れ 110 フレーム (2.29 ms、うち鍵待ち 38)");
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
  expect(findDevice(song, 1102)?.host.id).toBe(11);
  expect(findDevice(song, 5)).toBeNull();
});

test("setting and removing name the device by id", () => {
  const at = { track: { id: 10 }, device: { id: gain.id } };
  expect(setParam(bass, gain, "gain_db", 3)).toEqual({ type: "device_set_param", ...at, param: "gain_db", value: 3 });
  expect(removeDevice(bass, gain)).toEqual({ type: "device_remove", ...at });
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

test("a note device goes last before the source, and stays before it however it is moved", () => {
  const [scale, chord] = [scaleDevice(), chordDevice()];
  expect(insertDevice(bass, "chord")(song)).toMatchObject({ position: 1, kind: "chord" });
  const noted = project({ tracks: [track({ devices: [scale, chord, ...bass.devices] })] });
  expect(insertDevice(bass, "arpeggiator")(noted)).toMatchObject({ position: 3 });
  expect(insertDevice(bass, "eq")(noted)).toMatchObject({ position: 8 });
  expect(shiftDevice(scale.id, 1)(noted)).toMatchObject({ position: 2 });
  expect(shiftDevice(chord.id, 1)(noted)).toBeNull();
  expect(shiftDevice(drive.id, -1)(noted)).toBeNull();
  expect(shiftDevice(crush.id, -1)(noted)).toMatchObject({ position: 4 });
  expect(moveDevice(scale.id, instrument.id)(noted)).toMatchObject({ position: 2 });
  expect(moveDevice(scale.id, null)(noted)).toBeNull();
  expect(moveDevice(gain.id, chord.id)(noted)).toBeNull();
});

test("each added note of a chord is on one row with its velocity", () => {
  const rows = rowsOf({ kind: "chord" });
  expect(rows).toHaveLength(6);
  expect(rows[1]?.numbers.map((dial) => dial.caption)).toEqual(["Note 2", "velocity"]);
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

test("the FM synth shows its own values and the amp envelope it shares with the sampler", () => {
  const ids = (instrument: "fm" | "sampler" | "saw") =>
    rowsOf({ kind: "instrument", instrument }).flatMap(({ choice, numbers }) => [
      ...(choice ? [choice.id] : []),
      ...numbers.map(({ param }) => param),
    ]);
  const amp = ["smp_attack_ms", "smp_decay_ms", "smp_sustain", "smp_release_ms", "smp_gain_db"];
  const index = ["fm_index", "fm_attack_ms", "fm_decay_ms", "fm_sustain"];
  expect(new Set(ids("fm"))).toEqual(new Set(["instrument", ...amp, "fm_ratio", "fm_fine", "fm_shape", ...index]));
  expect(ids("sampler").filter((id) => id.startsWith("fm_"))).toEqual([]);
  expect(ids("saw")).toEqual(["instrument"]);
  const row = rowsOf({ kind: "instrument", instrument: "fm" }).find(({ key }) => key === "fm_index");
  expect(row?.numbers.map(({ caption }) => caption)).toEqual(["Index", "attack", "decay", "sustain"]);
});
