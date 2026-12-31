import { expect, test } from "vitest";
import { dice } from "../test/dice";
import { clip, project, track, transport, view } from "../test/fixtures";
import { placement } from "../test/songRoll";
import { summariesOf } from "../test/summary";
import type { PlacementSummary, Project } from "../types";
import { checkedRequest } from "./premise";
import { clipToSong, sceneToSong, whyNotPut } from "./songPut";
import { barOf } from "./songLines";
import { endOfSong } from "./songSight";

const { song: _, ...PLAIN } = track();
const made = (songs: (PlacementSummary[] | null)[], numerator = 4, denominator = 4): Project =>
  project({
    tracks: songs.map((placements, at) => ({
      ...PLAIN,
      id: 10 + at,
      clips: summariesOf([clip({ id: 50 + at }), null]),
      song: { at: 1, placements },
    })),
    transport: transport({
      time_signature: { numerator, denominator },
      loop: { enabled: true, start: 0, end: 400 },
    }),
  });
/** 並びが null のトラックは、まだ届いていないもの。 */
const withSongs = (...[songs, ...signature]: Parameters<typeof made>): Project => {
  const whole = made(songs, ...signature);
  const tracks = whole.tracks.map((own, at) => ({ ...own, song: { at: 1, placements: songs[at] ?? null } }));
  return { ...whole, tracks };
};

test("the end is the bar after the last placement of any track, not the end of the loop", () => {
  expect(endOfSong(withSongs([[], []]))).toBe(0);
  expect(endOfSong(withSongs([[placement(1, 0, 8)], [placement(2, 0, 9)]]))).toBe(12);
  expect(endOfSong(withSongs([[placement(1, 0, 8)], []]))).toBe(8);
  expect(endOfSong(withSongs([[placement(1, 0, 8)]], 7, 8))).toBe(10.5);
  expect(endOfSong(withSongs([[placement(1, 0, 8)], null]))).toBeNull();
});

/** でたらめな曲と拍子。終わりが、小節の頭でない・何かに重なる・1 小節より離れているなら、その種。 */
function wrongEnd(seed: number): number[] {
  const roll = dice(seed);
  const [numerator, denominator] = [1 + Math.floor(roll() * 12), 2 ** Math.floor(roll() * 5)];
  const songs = Array.from({ length: 4 }, (__, at) =>
    roll() < 0.3 ? [] : [placement(at, 0, 1), placement(at + 10, 1, 1 + roll() * 300)],
  );
  const end = endOfSong(withSongs(songs, numerator, denominator)) ?? -1;
  const bar = barOf({ numerator, denominator });
  const last = Math.max(0, ...songs.flat().map((own) => own.end));
  return end % bar === 0 && end >= last && end - last < bar ? [] : [seed];
}
test("whatever the song and the signature, the end is the nearest free bar", () => {
  expect(Array.from({ length: 500 }, (__, seed) => seed + 1).flatMap((seed) => wrongEnd(seed))).toEqual([]);
});

const SONG = withSongs([[placement(1, 0, 8)], []]);
const UNREAD = "曲を読んでいるので、まだ終わりが分かりません";
const INTRO = { id: 1 };
const RIFF = { track: 10, clip: 50 };

test("a scene and a clip go to the end of the whole song, and nothing is sent without one", () => {
  expect(sceneToSong(INTRO)(SONG)).toEqual({
    type: "arrange_scene",
    scene: INTRO,
    start: 8,
    length: null,
    rests: false,
  });
  expect(clipToSong({ track: 11, clip: 51 })(SONG)).toEqual({
    type: "arrange_add",
    track: { id: 11 },
    scene: { clip: 51 },
    start: 8,
    length: null,
  });
  const unread = withSongs([null, []]);
  expect([sceneToSong(INTRO)(unread), clipToSong(RIFF)(unread)]).toEqual([null, null]);
  // 2 行めのシーンには、クリップが無い。
  expect([sceneToSong({ id: 2 })(SONG), sceneToSong({ id: 9 })(SONG)]).toEqual([null, null]);
  expect([clipToSong({ track: 11, clip: 50 })(SONG), clipToSong({ track: 10, clip: 99 })(SONG)]).toEqual([null, null]);
  expect([whyNotPut(SONG, INTRO), whyNotPut(SONG)]).toEqual([null, null]);
  expect(whyNotPut(SONG, { id: 2 })).toContain("クリップがありません");
  expect([whyNotPut(unread, INTRO), whyNotPut(unread)]).toEqual([UNREAD, UNREAD]);
});

/** {@link SONG} を見て押したものを、`now` へ送れるか。 */
const holdsFor = (now: Project) =>
  [sceneToSong(INTRO), clipToSong(RIFF)].map((put) => {
    const command = put(SONG);
    if (command === null) throw new Error("何も作られませんでした");
    return checkedRequest([command], view({ project: SONG }), view({ project: now })) !== null;
  });

test("a start that is no longer the end is not sent", () => {
  expect(holdsFor(SONG)).toEqual([true, true]);
  expect(holdsFor({ ...SONG, scenes: SONG.scenes.slice(1) })).toEqual([false, true]);
  expect(holdsFor(withSongs([[placement(1, 0, 8)], [placement(2, 8, 12)]]))).toEqual([false, false]);
});
