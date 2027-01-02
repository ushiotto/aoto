import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import type { Strip } from "../types";
import type { Intent } from "./action";
import {
  formatPan,
  offTitle,
  rackCount,
  setMonitor,
  stepMaster,
  stepMix,
  stepped,
  toggleArm,
  toggleOff,
  toggleMute,
  toggleSolo,
} from "./mixer";

const strip = (overrides: Partial<Strip> = {}): Strip => ({ ...track().strip, ...overrides });
const on = (overrides: Partial<Strip>, intent: Intent) =>
  intent(project({ tracks: [track({ strip: strip(overrides) })] }));

test("a step moves by one notch and stops at the ends of the table", () => {
  expect(stepped("volume_db", 0, 1)).toBe(1);
  expect(stepped("volume_db", 5.5, 1)).toBe(6);
  expect(stepped("volume_db", 6, 1)).toBeNull();
  expect(stepped("volume_db", -70, -1)).toBeNull();
  expect(stepped("pan", 0.2, 1)).toBe(0.3);
  expect(stepped("pan", 0.1, -1)).toBe(0);
  expect(stepped("pan", -1, -1)).toBeNull();
});

test("strip steps start from the current value of the track and address it by id", () => {
  expect(on({ volume_db: -6 }, stepMix(track(), "volume_db", -1).stepped)).toEqual({
    type: "track_set_mix",
    track: { id: 10 },
    param: "volume_db",
    value: -7,
  });
  expect(on({ pan: 1 }, stepMix(track(), "pan", 1).stepped)).toBeNull();
});

test("the switches flip the value the track has now", () => {
  expect(on({}, toggleMute(track()))).toEqual({ type: "track_set_mute", track: { id: 10 }, muted: true });
  expect(on({ muted: true }, toggleMute(track()))).toEqual({ type: "track_set_mute", track: { id: 10 }, muted: false });
  expect(on({ soloed: true }, toggleSolo(track()))).toMatchObject({ type: "track_set_solo", soloed: false });
  expect(on({}, toggleOff(track()))).toEqual({ type: "track_set_off", track: { id: 10 }, off: true });
  expect(on({ off: true }, toggleOff(track()))).toMatchObject({ type: "track_set_off", off: false });
  expect(on({}, toggleArm(track()))).toMatchObject({ type: "track_set_arm", armed: true });
  expect(on({}, setMonitor(track(), "in"))).toMatchObject({ type: "track_set_monitor", monitor: "in" });
  expect(on({ monitor: "in" }, setMonitor(track(), "in"))).toBeNull();
});

test("nothing is sent for a track that is gone", () => {
  const gone = track({ id: 99 });
  for (const intent of [
    stepMix(gone, "pan", 1).stepped,
    toggleMute(gone),
    toggleSolo(gone),
    toggleArm(gone),
    toggleOff(gone),
  ]) {
    expect(intent(project())).toBeNull();
  }
});

test("the master steps its own volume", () => {
  expect(stepMaster(-1).stepped(project({ master: { volume_db: -2, devices: [] } }))).toEqual({
    type: "master_set_volume",
    volume_db: -3,
  });
  expect(stepMaster(1).stepped(project({ master: { volume_db: 6, devices: [] } }))).toBeNull();
});

test("pan reads as a side and an amount", () => {
  expect([-1, -0.5, 0, 0.3, 1].map((pan) => formatPan(pan))).toEqual(["L100", "L50", "C", "R30", "R100"]);
});

test("the button that opens the chain says how many racks there are", () => {
  expect([rackCount(), rackCount([]), rackCount([{ id: 1, chains: [] }])]).toEqual(["", "", " ラック 1"]);
});

test("the switch tells that what is keyed by the track stops, or which group holds it", () => {
  expect(offTitle(null)).toContain("鍵");
  expect(offTitle("Drums")).toBe("グループ Drums がオフなので、このトラックも鳴らない");
});
