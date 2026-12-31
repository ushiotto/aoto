import { expect, test } from "vitest";
import { playhead, slotState } from "../test/fixtures";
import { at, drawn } from "../test/laneFixtures";
import { CUTOFF, HOLD, lfo, lfoAlong, lfoSong, PAN } from "../test/lfoFixtures";
import { summarize } from "../test/summary";
import { placement } from "../test/songRoll";
import type { Lfo, Playhead } from "../types";
import { bandAt, bandStyles, bandText, swingMoves, swingsOf, swingText, type Swing } from "./swing";

const PAN_NAME = "track_mix/id:10/pan";
const pan = (depth: number, change: Partial<Lfo> = {}) => lfo({ targets: [{ target: PAN, depth }], ...change });
const moment = (beats: number, played: number | null = null) => ({
  beats,
  unwrapped: beats,
  played,
  countingIn: false,
});
const none = playhead();

function swingOf(lfos: Lfo[], now: Playhead = none, points: Parameters<typeof at>[] = []): Swing {
  const lines = points.length === 0 ? [] : [{ target: PAN, points: points.map((point) => at(...point)) }];
  // 鳴っているクリップは、開いていない: 線は、要約に付いた点から読む。
  const song = drawn(lines);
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

test("under an envelope the band follows the line, not the knob", () => {
  const now = playhead({ rolling: true, slots: [slotState(10, 50)] });
  const swing = swingOf([pan(0.1)], now, [
    [0, -1],
    [4, 1],
  ]);
  expect(swing.line).not.toBeNull();
  expect(bandAt(swing, 1, moment(2))?.low).toBeCloseTo(0.4);
  expect(bandAt(swing, 1, moment(3))?.low).toBeCloseTo(0.65);
});

test("a hand that took the value over is the base again", () => {
  const overrides = [{ track: 10, target: PAN, launch: 1 }];
  const now = playhead({ rolling: true, slots: [slotState(10, 50)], overrides });
  const swing = swingOf([pan(0.1)], now, [[0, -1]]);
  expect(swing.line).toBeNull();
  expect(bandAt(swing, 0, moment(0))?.low).toBeCloseTo(0.4);
});

test("where the line stands is not known yet, so nothing is drawn, only said", () => {
  const slots = [{ ...slotState(10, 50), origin: null }];
  const swing = swingOf([pan(0.1)], playhead({ rolling: true, slots }), [[0, -1]]);
  expect(bandAt(swing, 0, moment(0))).toBeNull();
  expect([bandText(null), bandStyles("")]).toEqual(["", null]);
  expect(swingText(swing)).toContain("LFO 1");
});

test("a line too long for the summary has no band, not one around the knob", () => {
  const now = playhead({ rolling: true, slots: [slotState(10, 50)] });
  const long = Array.from({ length: 257 }, (_, index): Parameters<typeof at> => [index / 64, -1]);
  expect(bandAt(swingOf([pan(0.1)], now, long.slice(1)), 1, moment(1))?.low).toBe(0);
  const swing = swingOf([pan(0.1)], now, long);
  expect(bandAt(swing, 1, moment(1))).toBeNull();
  expect(swingText(swing)).toContain("LFO 1");
});

/** パンを揺らすトラックに `change` を足して、拍 `beats` を鳴らしているところ。 */
const bandOver = (change: Parameters<typeof lfoAlong>[1], beats: number) => {
  const project = lfoAlong([pan(0.1)], change);
  const swing = swingsOf({ project, playhead: playhead({ rolling: true, beats }) }).get(PAN_NAME);
  if (swing === undefined) throw new Error("nothing swings");
  return [bandAt(swing, 0.5, moment(beats)), swingMoves(swing), swingText(swing)];
};

test("over a line of the song or of a placement nothing is drawn, only said: its points are not read", () => {
  const placed = placement(77, 4, 8);
  const song = { at: 1, placements: [{ ...placed, clip: { ...placed.clip, lines: [PAN] } }] };
  const said = "LFO 1 が ±10 % 揺らしています";
  expect(bandOver({ lines: [{ at: 1, target: PAN, points: 2 }] }, 5)).toEqual([null, false, said]);
  expect(bandOver({ song }, 5)).toEqual([null, false, said]);
  // 配置の外では、つまみのまわり。
  expect(bandOver({ song }, 8).slice(1)).toEqual([true, said]);
  expect(bandOver({ song }, 8)[0]).toMatchObject({ low: 0.65, high: 0.85 });
});

test("a rate in Hz has its mark by the seconds played, wherever the song is, and none while they are unknown", () => {
  const hz = swingOf([pan(0.25, { rate: { hz: 2 } })]);
  // 2 Hz の 1/8 秒は、サインの頂上。
  for (const beats of [0, 1, 77.7]) expect(bandAt(hz, 0, moment(beats, 5.125))?.mark).toBeCloseTo(0.75);
  expect(bandAt(hz, 0, moment(1, 5.375))?.mark).toBeCloseTo(0.25);
  expect(bandAt(hz, 0, moment(1))).toMatchObject({ low: 0.25, high: 0.75, mark: null });
  expect([hz, swingOf([pan(0.1), HOLD])].map((swing) => swingMoves(swing))).toEqual([true, true]);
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
