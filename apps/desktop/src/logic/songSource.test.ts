import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { TrackSource } from "../types";
import { returnAll, returnTrack, sourceWords } from "./songSource";
import { steady } from "./timed";

const FOUR = steady({ numerator: 4, denominator: 4 });
const words = (sources: TrackSource[]) => sourceWords({ playhead: { ...view().playhead, sources } }, 10, FOUR);

test("a track in the song has no word", () => {
  expect(words([{ track: 11, source: "session", next: null, target: null }])).toEqual({
    away: false,
    now: null,
    next: null,
    title: null,
  });
});

test("a track away says where its sound comes from", () => {
  expect(words([{ track: 10, source: "stopped", next: null, target: null }])).toEqual({
    away: true,
    now: "STOPPED",
    next: null,
    title: "このトラックは、曲の配置を鳴らしていない",
  });
});

test("what is waited for comes with its position, once the engine has set it", () => {
  expect(words([{ track: 10, source: "session", next: "song", target: 8 }]).next).toBe("→ SONG 3:1:000");
  expect(words([{ track: 10, source: "song", next: "session", target: null }])).toEqual({
    away: false,
    now: null,
    next: "→ SESSION",
    title: null,
  });
});

test("a return points at the track by its ID, or at none for all of them", () => {
  expect(returnTrack(10, false)).toEqual({ type: "arrange_return", track: { id: 10 }, now: false });
  expect(returnAll(true)).toEqual({ type: "arrange_return", track: null, now: true });
});
