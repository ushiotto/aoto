// テストのアプリ役が作る要約は、本物のアプリが画面に渡すものと同じ。
import { expect, test } from "vitest";
import { DRIVEN_PROJECT, DRIVEN_SUMMARY } from "../../visual/scripts/driven";
import { audioClip, loops } from "./clipFixtures";
import { clip, project, track } from "./fixtures";
import { opening, summarize, wholeOf } from "./summary";

test("the summary of the tests is the one that the app writes", () => {
  expect(JSON.parse(JSON.stringify(summarize(DRIVEN_PROJECT, null)))).toEqual(DRIVEN_SUMMARY);
});

test("the content of a clip is in the project only while that clip is open", () => {
  const sound = audioClip({ id: 51 });
  const song = project({ tracks: [track({ clips: [clip({ id: 50 }), null] }), loops([sound, null])] });
  expect(song.open).toEqual(clip({ id: 50 }));
  expect(opening(song, 51).open).toEqual(sound);
  for (const none of [null, 99]) expect(opening(song, none)).not.toHaveProperty("open");
  expect(JSON.parse(JSON.stringify(song.tracks[1]?.clips.list?.[0]))).toEqual({
    id: 51,
    changed_at: 0,
    name: sound.name,
    length_beats: sound.length_beats,
    launch: sound.launch,
    audio: { asset: 70, region: { start: 0, end: 48_000 } },
  });
  expect(wholeOf(song.tracks[1]?.clips.list?.[0])).toBe(sound);
});

test("a clip in the song is a summary too, and can be the open one", () => {
  const target = { type: "track_mix" as const, param: "pan" as const };
  const placed = clip({ id: 60, envelopes: [{ target, points: [{ beat: 0, value: 0, shape: "linear" }] }] });
  const song = [{ start: 4, end: 12, offset: 1, stem: 50, clip: placed }];
  const whole = { ...project({ tracks: [] }), tracks: [{ ...track({ clips: [] }), clips: [], song }] };
  const shown = summarize(whole, 60);
  expect(shown.open).toEqual(placed);
  const own = shown.tracks[0]?.song?.list?.[0];
  expect(own).toMatchObject({ start: 4, end: 12, offset: 1, clip: { id: 60, notes: placed.notes.length } });
  expect(own?.clip.lines).toEqual([target]);
  expect(own?.clip).not.toHaveProperty("envelopes");
  expect(own).not.toHaveProperty("stem");
});

test("a line along the song is its target and the number of its points", () => {
  const target = { type: "track_mix" as const, param: "pan" as const };
  const point = { beat: 0, value: 0, shape: "linear" as const };
  const own = { ...track({ clips: [] }), lines: [{ target, points: [point, { ...point, beat: 2000 }] }] };
  const shown = summarize({ ...project({ tracks: [] }), tracks: [own] });
  expect(shown.tracks[0]?.lines).toMatchObject([{ at: 0, target, points: 2 }]);
  expect(summarize(shown).tracks).toEqual(shown.tracks);
});
