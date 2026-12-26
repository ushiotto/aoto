import { expect, test } from "vitest";
import { PARAMETERS } from "../parameters";
import { audioClip } from "../test/clipFixtures";
import { clip } from "../test/fixtures";
import { at, CUTOFF, CUTOFF_KEY, drawn, laneFor, PAN, SEND, VOLUME } from "../test/laneFixtures";
import { laneGroups, laneKey, laneNow, laneOf, laneTitle, pointingAt, pointsAt } from "./lane";

const song = drawn([{ target: CUTOFF, points: [at(0, 200), at(6, 800)] }]);
const [own] = song.tracks;
const open = own?.clips[0];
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
