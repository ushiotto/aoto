import { expect, test } from "vitest";
import { playhead, slotState } from "../test/fixtures";
import { at, drawn } from "../test/laneFixtures";
import { CUTOFF, lfo, lfoAlong, lfoSong, PAN } from "../test/lfoFixtures";
import { summarize } from "../test/summary";
import { placement } from "../test/songRoll";
import type { Lfo, Playhead } from "../types";
import { bandAt, bandStyles, bandText, swingsOf, swingText, type Swing } from "./swing";

const PAN_NAME = "track_mix/id:10/pan";
const pan = (depth: number, change: Partial<Lfo> = {}) => lfo({ targets: [{ target: PAN, depth }], ...change });
const moment = (beats: number, played: number | null = null) => ({
  beats,
  unwrapped: beats,
  played,
  countingIn: false,
});
const none = playhead();

function swingOf(lfos: Lfo[], now: Playhead = none, lined = false): Swing {
  const song = drawn(lined ? [{ target: PAN, points: [at(0, -1), at(4, 1)] }] : []);
  const tracks = song.tracks.map((track) => Object.assign({}, track, { lfos }));
  const found = swingsOf({ project: summarize({ ...song, tracks }, null), playhead: now }).get(PAN_NAME);
  if (found === undefined) throw new Error("nothing swings");
  return found;
}

test("every LFO on a value is said together, by its number", () => {
  const swings = swingsOf({ project: lfoSong(), playhead: none });
  expect(Array.from(swings.keys())).toEqual(["device_param/id:10/id:1004/cutoff_hz", PAN_NAME]);
  expect(Array.from(swings.values(), swingText)).toEqual([
    "LFO 1、2 が ±35 % 揺らしています",
    "LFO 1 が ±50 % 揺らしています",
  ]);
  expect(swingsOf({ project: lfoSong([pan(0)]), playhead: none }).size).toBe(0);
});

test("an LFO of the master sways its volume and its devices, under the names of their parts", () => {
  const song = lfoSong([]);
  const targets: Lfo["targets"] = [
    { target: { type: "track_mix", param: "volume_db" }, depth: 0.1 },
    { target: CUTOFF, depth: 0.2 },
  ];
  const project = { ...song, master: { ...song.master, lfos: [lfo({ targets })] } };
  expect(Array.from(swingsOf({ project, playhead: none }).keys())).toEqual([
    "master_volume",
    "device_param/master/id:1004/cutoff_hz",
  ]);
});

test("the band lies around the knob and is cut at the end; the mark is where the wave is", () => {
  const swing = swingOf([pan(0.5)]);
  // パン 0.5 は高さ 0.75。±0.5 の上は、端で切れる。
  expect(bandAt(swing, 0.5, moment(0))).toMatchObject({ low: 0.25, high: 1, mark: 0.75 });
  expect(bandAt(swing, 0.5, moment(3))?.mark).toBeCloseTo(0.25);
  expect(bandAt(swing, 0.5, moment(1))?.mark).toBe(1);
});

test("a line on the value is known, until a hand took it over", () => {
  const overrides = [{ track: 10, target: PAN, launch: 1 }];
  const slots = [slotState(10, 50)];
  expect([
    swingOf([pan(0.1)], none, true).lined,
    swingOf([pan(0.1)], playhead({ rolling: true, slots }), true).lined,
    swingOf([pan(0.1)], playhead({ rolling: true, slots, overrides }), true).lined,
  ]).toEqual([false, true, false]);
});

test("without the value it lies around, nothing is drawn, only said", () => {
  const swing = swingOf([pan(0.1)]);
  expect(bandAt(swing, null, moment(0))).toBeNull();
  expect([bandText(null), bandStyles("")]).toEqual(["", null]);
  expect(swingText(swing)).toContain("LFO 1");
});

/** パンを揺らすトラックに `change` を足して、拍 `beats` を鳴らしているところ。 */
const bandOver = (change: Parameters<typeof lfoAlong>[1], beats: number) => {
  const project = lfoAlong([pan(0.1)], change);
  const swing = swingsOf({ project, playhead: playhead({ rolling: true, beats }) }).get(PAN_NAME);
  if (swing === undefined) throw new Error("nothing swings");
  return [swing.lined, swingText(swing)];
};

test("a line of the song or of a placement is a line too, and outside the placement there is none", () => {
  const placed = placement(77, 4, 8);
  const song = { at: 1, list: [{ ...placed, clip: { ...placed.clip, lines: [PAN] } }] };
  const said = "LFO 1 が ±10 % 揺らしています";
  expect(bandOver({ lines: [{ at: 1, target: PAN, points: 2 }] }, 5)).toEqual([true, said]);
  expect(bandOver({ song }, 5)).toEqual([true, said]);
  expect(bandOver({ song }, 8)).toEqual([false, said]);
});

test("a rate in Hz has its mark by the seconds played, wherever the song is, and none while they are unknown", () => {
  const hz = swingOf([pan(0.25, { rate: { hz: 2 } })]);
  // 2 Hz の 1/8 秒は、サインの頂上。
  for (const beats of [0, 1, 77.7]) expect(bandAt(hz, 0, moment(beats, 5.125))?.mark).toBeCloseTo(0.75);
  expect(bandAt(hz, 0, moment(1, 5.375))?.mark).toBeCloseTo(0.25);
  expect(bandAt(hz, 0, moment(1))).toMatchObject({ low: 0.25, high: 0.75, mark: null });
});

test("an LFO by note has its band, but no one place where it is now", () => {
  const mixed = swingOf([pan(0.1), pan(0.2, { start: "note" })]);
  const band = bandAt(mixed, 0, moment(1, 1));
  expect([band?.low, band?.high, band?.mark].map((height) => height?.toFixed(3))).toEqual([
    "0.200",
    "0.800",
    undefined,
  ]);
  expect(swingText(mixed)).toBe("LFO 1、2 (ノートごと) が ±30 % 揺らしています");
});

test("the text of a band becomes its styles", () => {
  expect(bandStyles(bandText({ low: 0.25, high: 0.75, mark: 0.5 }))).toEqual({
    band: { left: "25.0%", width: "50.0%" },
    mark: { left: "50.0%" },
  });
  expect(bandStyles(bandText({ low: 0, high: 1, mark: null }))?.mark).toBeNull();
});

test("a frequency swings in octaves, as the engine does", () => {
  const seen = { project: lfoSong([lfo({ targets: [{ target: CUTOFF, depth: 0.1 }] })]), playhead: none };
  const bands = Array.from(swingsOf(seen).values(), (swing) => bandAt(swing, 1000, moment(0)));
  expect(bands).toHaveLength(1);
  // 1000 Hz の高さは log(1000 / 20) / log(20000 / 20)。そこから、上下に 0.1。
  const middle = Math.log(50) / Math.log(1000);
  expect(bands.map((band) => bandText(band))).toEqual([
    bandText({ low: middle - 0.1, high: middle + 0.1, mark: middle }),
  ]);
});
