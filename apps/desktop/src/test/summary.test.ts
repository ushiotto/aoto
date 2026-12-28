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
  expect(JSON.parse(JSON.stringify(song.tracks[1]?.clips[0]))).toEqual({
    id: 51,
    changed_at: 0,
    name: sound.name,
    length_beats: sound.length_beats,
    launch: sound.launch,
    audio: { asset: 70, region: { start: 0, end: 48_000 } },
  });
  expect(wholeOf(song.tracks[1]?.clips[0])).toBe(sound);
});
