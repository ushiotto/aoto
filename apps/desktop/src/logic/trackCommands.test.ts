import { expect, test } from "vitest";
import { devicesOf, fullChain, numberSent, project, track } from "../test/fixtures";
import type { Command, ParamId, ParamValue } from "../types";
import { chainOf, clamp } from "./chain";
import {
  type Direction,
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

/** 画面が送る形: トラックもデバイスも ID で指す (fixtures のデバイスの ID は、トラックの ID × 100 + チェーンの中の番号)。 */
const set = (trackId: number, device: number, param: ParamId, value: ParamValue): Command => ({
  type: "device_set_param",
  track: { id: trackId },
  device: { id: trackId * 100 + device },
  param,
  value,
});

test("choices set the kind directly, on the device with that id", () => {
  const drums = track({ id: 11 });
  const { instrument, drive, filter } = fullChain({ id: 11 });
  expect(setInstrument(drums, instrument, "hat")).toEqual(set(11, 1, "instrument", "hat"));
  expect(setDistortion(drums, drive, "clip")).toEqual(set(11, 2, "distortion", "clip"));
  expect(setFilter(drums, filter, "bandpass")).toEqual(set(11, 4, "filter", "bandpass"));
});

const BASS = track();

test("gain moves by 3 dB and drive by 6 dB, with no upper limit", () => {
  expect(stepGain(BASS, fullChain({ gain_db: 0 }).gain, 1)).toEqual(set(10, 5, "gain_db", 3));
  expect(stepGain(BASS, fullChain({ gain_db: 12 }).gain, 1)).toEqual(set(10, 5, "gain_db", 15));
  expect(stepGain(BASS, fullChain({ gain_db: 0 }).gain, -1)).toEqual(set(10, 5, "gain_db", -3));
  expect(stepDrive(BASS, fullChain({ drive_db: 6 }).drive, 1)).toEqual(set(10, 2, "drive_db", 12));
  expect(stepDrive(BASS, fullChain({ drive_db: 6 }).drive, -1)).toEqual(set(10, 2, "drive_db", 0));
});

test("crusher, cutoff and resonance step through their scales", () => {
  const { crush, filter } = fullChain({ crush_bits: 8, crush_rate_hz: 4000, cutoff_hz: 1000, resonance: 0.5 });
  expect(stepCrushBits(BASS, crush, -1)).toEqual(set(10, 3, "crush_bits", 6));
  expect(stepCrushRate(BASS, crush, 1)).toEqual(set(10, 3, "crush_rate_hz", 6000));
  expect(stepTrackCutoff(BASS, filter, 1)).toEqual(set(10, 4, "cutoff_hz", 1260));
  expect(stepTrackResonance(BASS, filter, 1)).toEqual(set(10, 4, "resonance", 0.6));
});

test("a control addresses its device by id, wherever it sits in the chain", () => {
  // CLI で並べ替えたチェーン: 音源、音量、フィルター。
  const { instrument, filter, gain } = devicesOf({ gain_db: 3 });
  const moved = chainOf(track({ devices: [instrument, gain, filter] }));
  const placed = { ...fullChain(), ...moved };
  expect(stepGain(BASS, placed.gain, 1)).toEqual(set(10, 5, "gain_db", 6));
  expect(setFilter(BASS, placed.filter, "lowpass")).toEqual(set(10, 4, "filter", "lowpass"));
});

/** `direction` へ `steps` 回動かしたときに送られる、数のパラメータの値すべて。 */
function walk(direction: Direction, steps: number): { param: ParamId; value: number }[] {
  const sent: { param: ParamId; value: number }[] = [];
  let state = fullChain();
  for (let step = 0; step < steps; step += 1) {
    const bits = numberSent(stepCrushBits(BASS, state.crush, direction));
    const rate = numberSent(stepCrushRate(BASS, state.crush, direction));
    const cutoff = numberSent(stepTrackCutoff(BASS, state.filter, direction));
    const resonance = numberSent(stepTrackResonance(BASS, state.filter, direction));
    sent.push(bits, rate, cutoff, resonance);
    state = fullChain({
      crush_bits: bits.value,
      crush_rate_hz: rate.value,
      cutoff_hz: cutoff.value,
      resonance: resonance.value,
    });
  }
  return sent;
}

test("the steps of every control stay inside the range of the parameter table", () => {
  // 範囲は Rust の表 (src/parameters.ts) だけが持つ。画面の刻みが、その外の値を作らないこと。
  const sent = [...walk(-1, 40), ...walk(1, 40)];
  expect(new Set(sent.map(({ param }) => param))).toEqual(
    new Set(["crush_bits", "crush_rate_hz", "cutoff_hz", "resonance"]),
  );
  expect(sent.filter(({ param, value }) => clamp(param, value) !== value)).toEqual([]);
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
