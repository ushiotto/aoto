import { expect, test } from "vitest";
import { SONG_PLACES } from "../bindings/SONG_PLACES";
import { project } from "../test/fixtures";
import { msTo, placeAfter, songTempo, tempoOf } from "./songTempo";

const song = songTempo(
  SONG_PLACES.start,
  SONG_PLACES.changes.map(([at, bpm]) => ({ at, bpm })),
);

test.each(SONG_PLACES.places)("from beat %s, looping %j, after %s ms the song is where the engine is", (...place) => {
  const [from, loop, ms, beat] = place;
  const turns = loop && { start: loop[0], end: loop[1] };
  const { beats, unwrapped } = placeAfter(song, from, ms, turns);
  // アプリの拍は、tick 未満を切り捨てる。
  expect(beats).toBeCloseTo(beat, 5);
  // 折り返した分は、ループの長さの何倍か。
  const laps = turns === null ? 0 : (unwrapped - beats) / (turns.end - turns.start);
  expect(laps).toBeCloseTo(Math.round(laps), 9);
});

test("the time to a beat adds up the stretches before it", () => {
  const own = songTempo(120, [
    { at: 2, bpm: 60 },
    { at: 4, bpm: 240 },
  ]);
  expect([0, 1, 2, 3, 4, 6].map((beat) => msTo(own, beat))).toEqual([0, 500, 1000, 2000, 3000, 3500]);
});

test("the beat without the turns counts every lap, over the changes inside", () => {
  // 1〜3 拍めを回る: 1 周は 500 + 1,000 ms。
  const own = songTempo(120, [{ at: 2, bpm: 60 }]);
  const after = (ms: number) => placeAfter(own, 0, ms, { start: 1, end: 3 });
  expect(after(1999)).toEqual({ beats: 2.999, unwrapped: 2.999 });
  expect(after(2000)).toEqual({ beats: 1, unwrapped: 3 });
  expect(after(2000 + 1500 * 2 + 750)).toEqual({ beats: 2.25, unwrapped: 8.25 });
});

test("the same tempo is the same song, so that nothing starts again when it is drawn again", () => {
  expect(tempoOf(project({ tempo: 97.5 }))).toBe(tempoOf(project({ tempo: 97.5 })));
  expect(msTo(tempoOf(project({ tempo: 60 })), 3)).toBe(3000);
});
