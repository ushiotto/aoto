import { expect, test } from "vitest";
import { clip, playhead, slotState, track as trackOf } from "../test/fixtures";
import { at, CUTOFF, drawn, PAN, SEND, VOLUME } from "../test/laneFixtures";
import { MACRO, MACRO_NAME, RESONANCE, song } from "../test/macroLineFixtures";
import { summarize } from "../test/summary";
import { DRIVEN_CASES, DRIVEN_SUMMARY } from "../../visual/scripts/driven";
import type { Override, Playhead, SlotPhase, SourceKind } from "../types";
import type { LaneTarget } from "./laneScale";
import { drives, markOf, nameOf, type Drive } from "./driven";

const project = drawn([
  { target: CUTOFF, points: [at(0, 200)] },
  { target: SEND, points: [at(3, -6)] },
  // 終わりより後ろの点だけの線は、何も動かさない。
  { target: PAN, points: [at(4, 1)] },
]);
const names = (phase: SlotPhase, rolling = true, sounding = 50) =>
  Array.from(drives({ project, playhead: playhead({ rolling, slots: [slotState(10, sounding, phase)] }) }).keys());

test("the envelopes of a sounding clip drive their targets", () => {
  expect(names("playing")).toEqual(["device_param/id:10/id:1004/cutoff_hz", "send_level/id:10/id:20"]);
});

test("a clip that only waits, a stopped transport and another clip drive nothing", () => {
  expect(names("queued")).toEqual([]);
  expect(names("playing", false)).toEqual([]);
  expect(names("playing", true, 99)).toEqual([]);
  expect(Array.from(drives({ project: { ...project, tracks: [] }, playhead: playhead({ rolling: true }) }))).toEqual(
    [],
  );
});

const [bass = trackOf()] = drawn([]).tracks;
const SONG = { ...project, tracks: [{ ...bass, lines: [{ at: 0, target: PAN, points: 1 }] }] };
const from = (source: SourceKind) => ({ sources: [{ track: 10, source, next: null, target: null }] });
/** `now` のときに、曲の線が動かしている先。 */
const drivenIn = (now: Partial<Playhead>) => Array.from(drives({ project: SONG, playhead: playhead(now) }).keys());

test("a line along the song drives its value, stopped or not, until the track leaves the song", () => {
  for (const now of [{}, { rolling: true }, from("song")]) expect(drivenIn(now)).toEqual(["track_mix/id:10/pan"]);
  for (const now of [from("session"), from("stopped")]) expect(drivenIn(now)).toEqual([]);
});

test("the lines of the master drive its volume and its devices, whatever the tracks do", () => {
  const lines = [VOLUME, CUTOFF].map((target) => ({ at: 0, target, points: 1 }));
  const own = { ...SONG, master: { ...SONG.master, lines } };
  const now = playhead(from("session"));
  // 音量の名前は、マスターの音量の部品のもの。
  expect(Array.from(drives({ project: own, playhead: now }).keys())).toEqual([
    "master_volume",
    "device_param/master/id:1004/cutoff_hz",
  ]);
});

test("the screen and the core name the same targets, in every phase", () => {
  expect(new Set(DRIVEN_CASES.map(({ driven }) => driven.length)).size).toBeGreaterThan(2);
  for (const { playhead: now, driven } of DRIVEN_CASES) {
    const expected = driven.map(({ track, target }) => nameOf(track, target));
    const shown = Array.from(drives({ project: DRIVEN_SUMMARY, playhead: now })).filter(([, own]) => own !== "by_hand");
    expect(new Set(shown.map(([name]) => name))).toEqual(new Set(expected));
  }
});

test("a value taken over by hand is marked as such, and stays so where no line is", () => {
  const overrides = [
    { track: 10, target: CUTOFF, launch: 1 },
    { track: 10, target: PAN, launch: 1 },
  ];
  const now = playhead({ rolling: true, slots: [slotState(10, 50, "playing")], overrides });
  expect(Array.from(drives({ project, playhead: now }))).toEqual([
    ["device_param/id:10/id:1004/cutoff_hz", "by_hand"],
    ["send_level/id:10/id:20", "driven"],
    ["track_mix/id:10/pan", "by_hand"],
  ]);
});

/** 線も上書きもない部品の印。 */
const UNMARKED = markOf(new Map<string, Drive>().get("none"));

test("the mark says why, and an unmarked part stays as it was", () => {
  expect(markOf("driven").say("800 Hz")).toMatch(/^800 Hz。いまはエンベロープ/u);
  expect(markOf("driven").classOf("dial-value")).toBe("dial-value driven");
  expect([UNMARKED.say("800 Hz"), UNMARKED.note, UNMARKED.classOf("")]).toEqual(["800 Hz", undefined, undefined]);
  expect(markOf("by_hand").say("800 Hz")).toMatch(/^800 Hz。エンベロープを手で上書き/u);
  expect(markOf("by_hand").classOf("dial-value")).toBe("dial-value by-hand");
  expect([markOf("by_hand"), markOf("driven")].map(({ byHand }) => byHand)).toEqual([true, false]);
});

const marks = (held: Override["target"][], ...lines: LaneTarget[]) => {
  const overrides = held.map((target) => ({ track: 10, target, launch: 1 }));
  const now = { project: song(...lines), playhead: playhead({ overrides }) };
  return Object.fromEntries(drives(now));
};
const CUTOFF_NAME = "device_param/id:10/id:1004/cutoff_hz";
const RESONANCE_NAME = "device_param/id:10/id:1004/resonance";

test("a knob says whose line moves it, and a macro whether the hand has all of it or a part", () => {
  expect(marks([], MACRO, CUTOFF)).toEqual({
    [CUTOFF_NAME]: "driven",
    [RESONANCE_NAME]: "by_macro",
    [MACRO_NAME]: "driven",
  });
  expect(marks([RESONANCE], MACRO)).toMatchObject({ [MACRO_NAME]: "partly", [CUTOFF_NAME]: "by_macro" });
  expect(marks([RESONANCE, CUTOFF], MACRO)).toMatchObject({ [MACRO_NAME]: "by_hand" });
  // どの先も自分の線のほうが勝っていても、マクロの位置は動いている。
  expect(marks([], MACRO, CUTOFF, RESONANCE)).toMatchObject({ [MACRO_NAME]: "driven", [RESONANCE_NAME]: "driven" });
  // 自分の線のある先が残っているので、マクロの線は、まだ手のものではない。
  expect(marks([RESONANCE], MACRO, CUTOFF)).toMatchObject({ [MACRO_NAME]: "partly", [CUTOFF_NAME]: "driven" });
  // マクロの線が動かさない先を手で回しても、マクロの線は、そのまま。
  expect(marks([CUTOFF], MACRO, CUTOFF)).toMatchObject({ [MACRO_NAME]: "driven", [CUTOFF_NAME]: "by_hand" });
  expect([markOf("partly"), markOf("by_macro")].map(({ byHand }) => byHand)).toEqual([true, false]);
});

/** クリップの線 `inClip` と曲の線 `inSong` が、どちらも Resonance を動かすときの印。 */
function heldBy(inClip: LaneTarget, inSong: LaneTarget) {
  const along = song(inSong);
  const clips = [clip({ envelopes: [{ target: inClip, points: [at(0, 0.5)] }] })];
  const tracks = along.tracks.map((own) => ({ ...own, clips }));
  const now = playhead({ rolling: true, slots: [slotState(10, 50, "playing")] });
  return drives({ project: summarize({ ...along, tracks }, null), playhead: now }).get(RESONANCE_NAME);
}

test("where a clip and the song both move a knob, the mark is that of the clip", () => {
  expect(heldBy(RESONANCE, MACRO)).toBe("driven");
  expect(heldBy(MACRO, RESONANCE)).toBe("by_macro");
});
