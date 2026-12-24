import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import {
  addScene,
  addTrack,
  formatBits,
  formatDb,
  formatRate,
  formatResonance,
  formatTempo,
  formatTrackNumber,
  launchScene,
  REDO,
  setDistortion,
  setFilter,
  setInstrument,
  stepCrushBits,
  stepCrushRate,
  stepDrive,
  stepGain,
  stepTempo,
  stepTrackCutoff,
  stepTrackResonance,
  UNDO,
} from "./trackCommands";

test("tempo moves by 1 BPM", () => {
  expect(stepTempo(project({ tempo: 120 }), 1)).toEqual({ type: "tempo_set", bpm: 121 });
  expect(stepTempo(project({ tempo: 120 }), -1)).toEqual({ type: "tempo_set", bpm: 119 });
});

test("new tracks and scenes are named after their number", () => {
  expect(addTrack(project())).toEqual({ type: "track_add", name: "Track 3" });
  expect(addScene(project())).toEqual({ type: "scene_add", name: "Scene 3" });
});

test("scene launch and history", () => {
  expect(launchScene({ id: 2, name: "Drop" })).toEqual({ type: "scene_launch", scene: { id: 2 } });
  expect(UNDO).toEqual({ type: "undo" });
  expect(REDO).toEqual({ type: "redo" });
});

const BY_ID = { id: 10 };

test("choices set the kind directly, on the track with that id", () => {
  const drums = track({ id: 11 });
  expect(setInstrument(drums, "hat")).toEqual({ type: "track_set_instrument", track: { id: 11 }, instrument: "hat" });
  expect(setDistortion(drums, "clip")).toEqual({ type: "track_set_distortion", track: { id: 11 }, distortion: "clip" });
  expect(setFilter(drums, "bandpass")).toEqual({ type: "track_set_filter", track: { id: 11 }, filter: "bandpass" });
});

test("gain moves by 3 dB and drive by 6 dB, with no upper limit", () => {
  expect(stepGain(track({ gain_db: 0 }), 1)).toEqual({ type: "track_set_gain", track: BY_ID, db: 3 });
  expect(stepGain(track({ gain_db: 12 }), 1)).toEqual({ type: "track_set_gain", track: BY_ID, db: 15 });
  expect(stepGain(track({ gain_db: 0 }), -1)).toEqual({ type: "track_set_gain", track: BY_ID, db: -3 });
  expect(stepDrive(track({ drive_db: 6 }), 1)).toEqual({ type: "track_set_drive", track: BY_ID, db: 12 });
  expect(stepDrive(track({ drive_db: 6 }), -1)).toEqual({ type: "track_set_drive", track: BY_ID, db: 0 });
});

test("crusher, cutoff and resonance step through their scales", () => {
  const state = track({ crush_bits: 8, crush_rate_hz: 4000, cutoff_hz: 1000, resonance: 0.5 });
  expect(stepCrushBits(state, -1)).toEqual({ type: "track_set_crush_bits", track: BY_ID, bits: 6 });
  expect(stepCrushRate(state, 1)).toEqual({ type: "track_set_crush_rate", track: BY_ID, hz: 6000 });
  expect(stepTrackCutoff(state, 1)).toEqual({ type: "track_set_cutoff", track: BY_ID, hz: 1260 });
  expect(stepTrackResonance(state, 1)).toEqual({ type: "track_set_resonance", track: BY_ID, amount: 0.6 });
});

test("values are shown the way the strip prints them", () => {
  expect(formatTempo(120)).toBe("120.00");
  expect(formatTempo(98.5)).toBe("98.50");
  expect(formatDb(-3)).toBe("-3");
  expect(formatDb(4.4)).toBe("4");
  expect(formatResonance(0.30000001192092896)).toBe("0.3");
  expect(formatBits(0)).toBe("off");
  expect(formatBits(12)).toBe("12");
  expect(formatRate(0)).toBe("off");
  expect(formatRate(11025)).toBe("11k");
  expect(formatTrackNumber(3)).toBe("03");
  expect(formatTrackNumber(12)).toBe("12");
});
