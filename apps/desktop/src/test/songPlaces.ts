// アプリの答えの表 (途中でテンポの変わる曲で、エンジンがいた拍) と、画面の数え方の答えを並べる。答え合わせだけに使い、アプリには入れない。
import { SONG_PLACES } from "../bindings/SONG_PLACES";
import { placeAfter, songTempo } from "../logic/songTempo";

const song = songTempo(
  SONG_PLACES.start,
  SONG_PLACES.changes.map(([at, bpm]) => ({ at, bpm })),
);

/** `laps` は、画面が折り返した回数: 折り返さずに数えた拍との差が、ループの長さの何倍か。 */
export const PLACES = SONG_PLACES.places.map(([from, loop, ms, app]) => {
  const turns = loop && { start: loop[0], end: loop[1] };
  const { beats, unwrapped } = placeAfter(song, from, ms, turns);
  return {
    name: `from ${from}, looping ${turns ? `${turns.start} to ${turns.end}` : "nothing"}, after ${ms} ms`,
    app,
    window: beats,
    laps: turns ? (unwrapped - beats) / (turns.end - turns.start) : 0,
  };
});
