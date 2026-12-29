import { expect, test } from "vitest";
import { PARAMETERS } from "../parameters";
import { audioClip } from "../test/clipFixtures";
import { clip, track } from "../test/fixtures";
import { at, CUTOFF, CUTOFF_KEY, drawn, laneFor, PAN, SEND, VOLUME } from "../test/laneFixtures";
import type { EnvelopePoint, Project } from "../types";
import { laneGroups, laneKey, laneNow, laneOf, laneTitle, pointingAt, pointsAt, sameLane, songLaneOf } from "./lane";

const song = drawn([{ target: CUTOFF, points: [at(0, 200), at(6, 800)] }]);
const [own] = song.tracks;
const { open } = song;
if (!own || !open) throw new Error("the fixture has a clip");

const DRAWN = PARAMETERS.filter(({ automation }) => automation !== "never");

test("every target the core takes is offered, by device, and the drawn ones are marked", () => {
  const groups = laneGroups(song, own, open);
  expect(groups.map(({ label }) => label).slice(0, 2)).toEqual(["Bass", "2 Drive"]);
  expect(groups[0]?.options.map(({ label }) => label)).toEqual(["音量", "パン", "センド 02 Room"]);
  const kinds = new Set(own.devices.map(({ kind }) => kind));
  const offered = groups.slice(1).flatMap(({ options }) => options.map(({ target }) => target));
  expect(offered.map((target) => laneKey(target).split("/").at(-1))).toEqual(
    own.devices.flatMap(({ kind }) => DRAWN.filter(({ device }) => device === kind).map(({ id }) => id)),
  );
  expect(kinds.size).toBeGreaterThan(3);
  expect(groups.flatMap(({ options }) => options.filter(({ drawn: has }) => has).map(({ key }) => key))).toEqual([
    CUTOFF_KEY,
  ]);
});

test("a lane knows its points, the value of the knob, and the length of the clip", () => {
  expect(laneOf(song, own, open, CUTOFF_KEY)).toMatchObject({
    at: { track: 10, clip: 50 },
    target: CUTOFF,
    stored: 1000,
    length: 4,
    onWave: false,
    points: [{ beat: 0 }, { beat: 6 }],
  });
  expect(laneFor(CUTOFF).name).toMatch(/^4 Filter /u);
  expect([VOLUME, PAN, SEND].map((target) => laneFor(target).stored)).toEqual([0, 0, -12]);
  expect(laneFor(VOLUME)).toMatchObject({ name: "音量", points: [] });
});

test("a lane of an audio clip knows that it stands over a waveform", () => {
  const sound = audioClip({ id: 51 });
  expect(laneOf(song, own, sound, laneKey(VOLUME))?.onWave).toBe(true);
});

test("a lane ends with its clip, its device and its send", () => {
  const lane = laneFor(CUTOFF);
  expect(laneNow(song, lane)?.points).toHaveLength(2);
  expect(laneNow(drawn([], { clips: [null, null] }), lane)).toBeNull();
  expect(laneNow(drawn([], { devices: [] }), lane)).toBeNull();
  expect(laneNow(drawn([], { sends: [] }), laneFor(SEND))).toBeNull();
  expect(laneNow({ ...song, tracks: [] }, lane)).toBeNull();
  expect(laneOf(song, own, open, null)).toBeNull();
});

test("a command points by ID, and a clip without envelopes has no points", () => {
  expect(pointingAt(CUTOFF)).toEqual({ ...CUTOFF, device: { id: 1004 } });
  expect(pointingAt(SEND)).toEqual({ type: "send_level", to: { id: 20 } });
  expect(pointingAt(PAN)).toEqual(PAN);
  expect(pointsAt(null, laneKey(PAN))).toEqual([]);
  expect(pointsAt(clip(), laneKey(PAN))).toEqual([]);
  expect([laneTitle(clip()), laneTitle(open)]).toEqual(["Env…", "Env… (1)"]);
});

const HERE = { sight: { start: 8, end: 24 }, step: 1 };
/** パンの線のあるトラック。点は、開いていれば `open_line` にある。 */
function songWith(points: EnvelopePoint[], opened = true): Project {
  const own = drawn([]);
  const lines = points.length > 0 ? { lines: [{ at: 0, target: PAN, points: points.length }] } : {};
  const [bass = track(), ...rest] = own.tracks;
  const line = { track: 10, line: { target: PAN, points } };
  return { ...own, tracks: [{ ...bass, ...lines }, ...rest], ...(opened && { open_line: line }) };
}
const songLane = (song: Project, target = PAN) => songLaneOf(song, song.tracks[0] ?? track(), laneKey(target), HERE);

test("a lane along the song shows the points of the open line, and says when they are not here yet", () => {
  const song = songWith([at(0, 0), at(12, 1)]);
  expect(songLane(song)).toMatchObject({ at: { track: 10, clip: "song" }, ...HERE, onWave: false });
  expect(songLane(song)).toHaveProperty("points", [at(0, 0), at(12, 1)]);
  expect(songLane(songWith([at(0, 0)], false))).toBe("unread");
  // 線の無い値は、読むものがない。開いているのが別の値の線でも、その点を出さない。
  expect(songLane(songWith([], false))).toHaveProperty("points", []);
  expect(songLane(song, VOLUME)).toHaveProperty("points", []);
  expect(songLaneOf(song, song.tracks[0] ?? track(), "track_mix/none", HERE)).toBeNull();
});

test("the lane of now keeps the place it looks at, and is gone with its track or its points", () => {
  const song = songWith([at(0, 0)]);
  const known = { at: { track: 10, clip: "song" as const }, key: laneKey(PAN), ...HERE };
  expect(laneNow(song, known)).toMatchObject({ ...HERE, points: [at(0, 0)] });
  expect(laneNow(songWith([at(0, 0)], false), known)).toBeNull();
  expect(laneNow(song, { ...known, at: { track: 99, clip: "song" } })).toBeNull();
});

test("the same value of two tracks along the song is two lanes", () => {
  const known = { at: { track: 10, clip: "song" as const }, key: laneKey(PAN) };
  expect(sameLane(known, { ...known })).toBe(true);
  expect(sameLane(known, { ...known, at: { track: 11, clip: "song" } })).toBe(false);
  expect(sameLane(known, { ...known, at: { track: 10, clip: 50 } })).toBe(false);
  expect(sameLane(known, { ...known, key: laneKey(VOLUME) })).toBe(false);
});
