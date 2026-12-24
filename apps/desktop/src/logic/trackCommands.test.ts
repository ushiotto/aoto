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
  expect(launchScene(2)).toEqual({ type: "scene_launch", scene: 2 });
  expect(UNDO).toEqual({ type: "undo" });
  expect(REDO).toEqual({ type: "redo" });
});

test("choices set the kind directly", () => {
  expect(setInstrument(2, "hat")).toEqual({ type: "track_set_instrument", track: 2, instrument: "hat" });
  expect(setDistortion(2, "clip")).toEqual({ type: "track_set_distortion", track: 2, distortion: "clip" });
  expect(setFilter(2, "bandpass")).toEqual({ type: "track_set_filter", track: 2, filter: "bandpass" });
});

test("gain moves by 3 dB and drive by 6 dB, with no upper limit", () => {
  expect(stepGain(1, track({ gain_db: 0 }), 1)).toEqual({ type: "track_set_gain", track: 1, db: 3 });
  expect(stepGain(1, track({ gain_db: 12 }), 1)).toEqual({ type: "track_set_gain", track: 1, db: 15 });
  expect(stepGain(1, track({ gain_db: 0 }), -1)).toEqual({ type: "track_set_gain", track: 1, db: -3 });
  expect(stepDrive(3, track({ drive_db: 6 }), 1)).toEqual({ type: "track_set_drive", track: 3, db: 12 });
  expect(stepDrive(3, track({ drive_db: 6 }), -1)).toEqual({ type: "track_set_drive", track: 3, db: 0 });
});

test("crusher, cutoff and resonance step through their scales", () => {
  const state = track({ crush_bits: 8, crush_rate_hz: 4000, cutoff_hz: 1000, resonance: 0.5 });
  expect(stepCrushBits(1, state, -1)).toEqual({ type: "track_set_crush_bits", track: 1, bits: 6 });
  expect(stepCrushRate(1, state, 1)).toEqual({ type: "track_set_crush_rate", track: 1, hz: 6000 });
  expect(stepTrackCutoff(1, state, 1)).toEqual({ type: "track_set_cutoff", track: 1, hz: 1260 });
  expect(stepTrackResonance(1, state, 1)).toEqual({ type: "track_set_resonance", track: 1, amount: 0.6 });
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
