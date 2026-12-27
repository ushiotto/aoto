import { expect, test } from "vitest";
import { transport } from "../test/fixtures";
import { CUTOFF, HOLD, lfo, lfoSong, lfoTrack, PAN } from "../test/lfoFixtures";
import { laneKey } from "./lane";
import {
  addLfo,
  addLfoRefusal,
  addTarget,
  addTargetRefusal,
  chipsOf,
  clearTarget,
  dialFill,
  loopNote,
  partAt,
  partsOf,
  partText,
  partValue,
  removeLfo,
  setPart,
  setRate,
  setSeed,
  setShape,
  SHAPES,
  stepPart,
  targetGroups,
  typedPart,
  type LfoPart,
} from "./lfo";

const AT = { track: 10, lfo: 30 };
const REFS = { track: { id: 10 }, lfo: { id: 30 } };
const PHASE: LfoPart = { ...AT, part: "phase" };
const DEPTH: LfoPart = { ...AT, part: "depth", target: PAN };
const POINTED = { type: "track_mix", param: "pan" };
const song = lfoSong();
/** 札ごとの、聞こえない理由。 */
const chips = (change: object) =>
  chipsOf(lfoSong([lfo()], change), lfoTrack([lfo()], change), lfo()).map(({ idle }) => idle);
const many = (count: number) => Array.from({ length: count }, (_, index) => lfo({ id: 30 + index }));
const loop = (end: number, enabled = true) => transport({ loop: { enabled, start: 0, end } });

test("a new LFO is a sine of one bar, in the signature of the song", () => {
  const signature = { numerator: 6, denominator: 8 };
  const waltz = { ...song, transport: transport({ time_signature: signature }) };
  expect(addLfo(10)(waltz)).toEqual({ type: "lfo_add", track: { id: 10 }, shape: "sine", rate: { beats: 3 } });
});

test("the whole of an LFO is set by its id", () => {
  expect(SHAPES).toHaveLength(6);
  expect(removeLfo(AT)).toEqual({ type: "lfo_remove", ...REFS });
  expect(setShape(AT, "square")).toEqual({ type: "lfo_set_shape", ...REFS, shape: "square" });
  expect(setRate(AT, { hz: 2 })).toEqual({ type: "lfo_set_rate", ...REFS, rate: { hz: 2 } });
  expect(clearTarget(AT, PAN)).toEqual({ type: "lfo_clear_target", ...REFS, target: POINTED });
});

test("a seed is a whole number from 0 to the largest of 32 bits", () => {
  expect(setSeed(AT, " 12 ")).toEqual({ type: "lfo_set_seed", ...REFS, seed: 12 });
  expect(setSeed(AT, "4294967295")).toMatchObject({ seed: 4_294_967_295 });
  expect(setSeed(AT, "4294967296")).toBeNull();
  expect(["", "-1", "1.5", "x"].map((typed) => setSeed(AT, typed))).toEqual([null, null, null, null]);
});

test("phase goes from 0 to 1, depth from -1 to 1, in steps of 1 % or 0.1 %", () => {
  expect([partAt(PHASE, -0.2, false), partAt(DEPTH, -1.2, false)]).toEqual([0, -1]);
  expect([partAt(DEPTH, 0.1234, false), partAt(DEPTH, 0.1234, true)]).toEqual([0.12, 0.123]);
  expect(partAt(DEPTH, -0.001, false)).toBe(0);
});

test("a value is sent only when it changes, and never brings back a target that is gone", () => {
  expect(setPart(PHASE, 0.25)(song)).toEqual({ type: "lfo_set_phase", ...REFS, phase: 0.25 });
  expect(setPart(DEPTH, 0.2)(song)).toEqual({ type: "lfo_set_depth", ...REFS, target: POINTED, depth: 0.2 });
  expect(setPart(DEPTH, -0.5)(song)).toBeNull();
  const unmapped = lfoSong([lfo({ targets: [] })]);
  expect(partValue(unmapped, DEPTH)).toBeNull();
  expect([setPart(DEPTH, 0.2)(unmapped), stepPart(DEPTH, 1, false)(unmapped)]).toEqual([null, null]);
});

test("an arrow moves 5 %, or 1 %, and stops at the end", () => {
  expect(stepPart(DEPTH, 1, false)(song)).toMatchObject({ depth: -0.45 });
  expect(stepPart(DEPTH, -1, true)(song)).toMatchObject({ depth: -0.51 });
  expect(stepPart(PHASE, -1, false)(song)).toBeNull();
});

test("values read and are typed in percent", () => {
  expect([partText(DEPTH, 0.125), partText(DEPTH, -0.5), partText(PHASE, 0.5)]).toEqual(["+12.5 %", "-50 %", "50 %"]);
  expect(["12.5", "-3 %", "250", "", "x"].map((typed) => typedPart(typed))).toEqual([0.125, -0.03, 2.5, null, null]);
});

test("a depth fills from the middle, a phase from the left", () => {
  expect(dialFill(DEPTH, -0.5)).toEqual({ left: "25%", width: "25%" });
  expect(dialFill(DEPTH, 1)).toEqual({ left: "50%", width: "50%" });
  expect(dialFill(PHASE, 0.25)).toEqual({ left: "0%", width: "25%" });
});

test("only the values of the track that a line can move are offered; one that is moved already is not added again", () => {
  const options = targetGroups(song, lfoTrack(), lfo()).flatMap((group) => group.options);
  const keys = options.map(({ key }) => key);
  expect(keys).toContain("send_level/id:20");
  expect(keys.filter((key) => /filter$|distortion|instrument/u.test(key))).toEqual([]);
  expect(options.filter(({ moved }) => moved).map(({ map }) => map)).toEqual([
    "track_mix/id:10/pan",
    "device_param/id:10/id:1004/cutoff_hz",
  ]);
  const volume = { type: "track_mix", param: "volume_db" } as const;
  expect(addTarget(AT, volume)(song)).toMatchObject({ type: "lfo_set_depth", depth: 0.1 });
  expect(addTarget(AT, PAN)(song)).toBeNull();
  expect(addTarget({ ...AT, lfo: 99 }, volume)(song)).toBeNull();
});

test("a chip says why its target is not heard", () => {
  expect(chips({})).toEqual([null, null]);
  const devices = lfoTrack().devices.map((device) => Object.assign({}, device, { bypassed: true }));
  expect(chips({ devices })).toEqual(["デバイスがバイパス中なので、聞こえない", null]);
  const crush = { type: "device_param", device: 1003, param: "crush_bits" } as const;
  const off = lfo({ targets: [{ target: crush, depth: 0.1 }] });
  expect(chipsOf(song, lfoTrack(), off).map(({ idle }) => idle)).toEqual(["つまみがオフなので、動かない"]);
});

test("eight LFOs, and eight targets each, are the most", () => {
  expect([addLfoRefusal(lfoTrack(many(7))), addLfoRefusal(lfoTrack(many(8)))]).toEqual([
    null,
    "LFO は、トラック 1 つに 8 個まで",
  ]);
  const targets = Array.from({ length: 8 }, (_, to) => ({ target: { type: "send_level", to } as const, depth: 0.1 }));
  expect([addTargetRefusal(lfo()), addTargetRefusal(lfo({ targets }))]).toEqual([null, "先は、LFO 1 つに 8 個まで"]);
});

test("a loop shorter than one turn is said, except for a rate in Hz", () => {
  expect(loopNote(lfo(), loop(2))).toContain("折り返す");
  expect([
    loopNote(lfo(), loop(4)),
    loopNote(lfo(), loop(2, false)),
    loopNote(lfo({ rate: { hz: 1 } }), loop(2)),
  ]).toEqual([null, null, null]);
});

test("a row stands after its chips, and the add button last, so that focus goes to the nearest", () => {
  const cutoff = laneKey(CUTOFF);
  expect(partsOf(lfoTrack([lfo(), HOLD]))).toEqual([
    `30:${cutoff}`,
    `30:${laneKey(PAN)}`,
    "30:",
    "30",
    `31:${cutoff}`,
    "31:",
    "31",
    "add",
  ]);
});
