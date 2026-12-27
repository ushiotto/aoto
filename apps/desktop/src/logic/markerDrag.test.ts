// マーカーのドラッグ: 拍はそのままで、隣を越えず、打音の頭に合い、並びか音が変わったら終わる。
import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { present } from "../test/present";
import { AT, MARKERS as M, warpSong } from "../test/warpFixtures";
import { soundClipIn } from "./clips";
import {
  clipWith,
  draggedMarkers,
  dragMarker,
  dragReading,
  dropMarker,
  grabMarker,
  liveMarkerDrag,
} from "./markerDrag";
import type { MarkerRow } from "./warpMarkers";
import { wholeOf } from "./waveWindow";

const ROW: MarkerRow = {
  at: AT,
  source: BREAK.source,
  markers: M,
  hits: [30_000],
  known: { start: 0, end: 48_000 },
  seen: wholeOf(48_000),
};
/** 480 px が 48,000 フレーム: 1 px が 100 フレーム。 */
const STRIP = { x: 100, width: 480 };
const GRAB = present(grabMarker(ROW, M[1], 343, STRIP));
const to = (x: number, free = false, row = ROW, drag = GRAB) => present(dragMarker(drag, row, x, STRIP, free));

test("a marker that is not in the row cannot be taken", () => {
  expect(grabMarker(ROW, { frame: 24_000, beat: 1.5 }, 0, STRIP)).toBeNull();
  expect(GRAB).toMatchObject({ index: 1, moved: false, to: M[1], onHit: false });
});

test("a press that moves less than 3 px moves nothing, and one that came back is still a drag", () => {
  expect(to(345)).toBe(GRAB);
  expect(to(346).to).toEqual({ frame: 24_300, beat: 1 });
  expect(to(341).to).toBe(M[1]);
  const back = to(344, false, ROW, to(360));
  expect(back.to).toEqual({ frame: 24_100, beat: 1 });
});

test("a marker follows the pointer from where it was taken, and stops before its neighbours", () => {
  expect(to(363).to).toEqual({ frame: 26_000, beat: 1 });
  const [low, high] = [to(-9000), to(9000)].map((drag) => drag.to.frame);
  expect(low).toBeGreaterThan(0);
  expect(high).toBeLessThan(48_000);
  // 1 拍は、999 BPM で 2,883 フレーム。
  expect([low, high]).toEqual([2883, 45_117]);
});

test("a strip that is not where it was when the marker was taken ends the drag", () => {
  for (const strip of [
    { x: 101, width: 480 },
    { x: 100, width: 960 },
  ])
    expect(dragMarker(GRAB, ROW, 363, strip, false)).toBeNull();
  const flat = { x: 100, width: 0 };
  const held = present(grabMarker(ROW, M[1], 100, flat));
  expect(dragMarker(held, ROW, 400, flat, false)).toBe(held);
});

test("a release moves the marker only while every marker is as it was taken, and warp is on", () => {
  const command = present(dropMarker(to(363)));
  const move = { type: "warp_marker_move", track: { id: 90 }, scene: { clip: 51 }, marker: 2, frame: 26_000, beat: 1 };
  expect(command(warpSong())).toEqual(move);
  expect(command(warpSong(M, false))).toBeNull();
  expect(command(warpSong([M[0], M[1], { frame: 48_000, beat: 3 }]))).toBeNull();
  expect(command(warpSong([M[0], { frame: 25_000, beat: 1 }, M[2]]))).toBeNull();
  expect(dropMarker(to(341))).toBeNull();
});

test("a hit within 6 px takes the marker, unless ⌘ is held", () => {
  expect(to(397)).toMatchObject({ to: { frame: 30_000, beat: 1 }, onHit: true });
  expect(to(396)).toMatchObject({ to: { frame: 29_300 }, onHit: false });
  expect(to(409)).toMatchObject({ to: { frame: 30_000 }, onHit: true });
  expect(to(397, true)).toMatchObject({ to: { frame: 29_400 }, onHit: false });
  // 掴んだあとに見つかった頭にも、合う。
  expect(to(363, false, { ...ROW, hits: [26_100] }).to.frame).toBe(26_100);
});

test("a drag goes on only while every marker and the sound are as they were", () => {
  const same = { ...ROW, markers: M.map((marker) => ({ ...marker })) };
  expect(liveMarkerDrag(GRAB, same)).toBe(GRAB);
  expect(liveMarkerDrag(GRAB, null)).toBeNull();
  expect(liveMarkerDrag(GRAB, { ...ROW, markers: M.slice(0, 2) })).toBeNull();
  expect(liveMarkerDrag(GRAB, { ...ROW, markers: [M[0], M[1], { frame: 48_000, beat: 3 }] })).toBeNull();
  expect(liveMarkerDrag(GRAB, { ...ROW, at: { ...AT, clip: 52 } })).toBeNull();
  expect(liveMarkerDrag(GRAB, { ...ROW, at: { ...AT, sound: "x" } })).toBeNull();
});

test("the drawing on the way has the marker where it is held, and says what a release changes", () => {
  const drag = to(363);
  const markers = [M[0], { frame: 26_000, beat: 1 }, M[2]];
  expect(draggedMarkers(drag)).toEqual(markers);
  const { clip } = present(soundClipIn(warpSong(), 51));
  expect(clipWith(clip, markers).audio.warp?.markers).toEqual(markers);
  const plain = present(soundClipIn(warpSong(null), 51)).clip;
  expect(clipWith(plain, markers)).toBe(plain);
  expect(dragReading(drag)).toBe("1 拍目を 541.7 ms に · 離すと確定");
  expect(dragReading(to(397))).toBe("1 拍目を 625 ms に (打音の頭) · 離すと確定");
});

test("a hit that is found under a resting pointer takes the marker only when the hand moves again", () => {
  const found = { ...ROW, hits: [26_100, 30_000] };
  const resting = to(363);
  expect(to(363, false, found, resting)).toBe(resting);
  expect(to(364, false, found, resting)).toMatchObject({ to: { frame: 26_100 }, onHit: true });
  // ⌘ を替えたのは、手の動き。
  expect(to(397, true, ROW, to(397))).toMatchObject({ to: { frame: 29_400 }, onHit: false });
});

test("in a window of a quarter of the sound, a pixel is a quarter of the frames, and so is the reach of a hit", () => {
  const near = { ...ROW, seen: { start: 18_000, end: 30_000, frames: 48_000 } };
  const held = present(grabMarker(near, M[1], 340, STRIP));
  expect(to(400, false, near, held).to.frame).toBe(25_500);
  const hits = { ...near, hits: [25_650] };
  expect([to(400, false, hits, held).to.frame, to(399, false, hits, held).to.frame]).toEqual([25_650, 25_475]);
});
