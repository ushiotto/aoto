import { expect, test } from "vitest";
import { AUDIO, SOURCE } from "../test/rules/cutClips";
import { passOf } from "./clipPass";
import { songTempo, timeFrom } from "./songTempo";

const WHOLE = [0, 48000] as const;

test("a sound of one second needs the beats that pass in it, in the lap that needs the most", () => {
  const song = songTempo(120, [{ at: 4, bpm: 240 }]);
  const laps = [0, 3, 8].map((head) => timeFrom(song, head));
  // 変わり目をまたぐ周は 1 拍 (0.5 秒) と 2 拍。越えたあとの周は 4 拍。
  expect(laps.map((lap) => passOf(AUDIO, SOURCE, { length: 4, tempo: 120, laps: [lap] }, WHOLE).needed)).toEqual([
    2, 3, 4,
  ]);
  const pass = passOf(AUDIO, SOURCE, { length: 4, tempo: 120, laps }, WHOLE);
  expect([pass.needed, pass.frameAfter(1)]).toEqual([4, 12000]);
});

test("without changes, and with a warp, one tempo or the markers decide", () => {
  const steady = passOf(AUDIO, SOURCE, { length: 4, tempo: 90 }, WHOLE);
  expect([steady.needed, steady.frameAfter(0.75)]).toEqual([1.5, 24000]);
  const markers = [
    { frame: 0, beat: 0 },
    { frame: 48000, beat: 3 },
  ];
  const warped = { ...AUDIO, warp: { enabled: true, mode: "beats" as const, markers } };
  const laps = [timeFrom(songTempo(20), 0)];
  expect(passOf(warped, SOURCE, { length: 4, tempo: 20, laps }, WHOLE).needed).toBe(3);
});
