import { expect, test } from "vitest";
import { clip, note, project, track } from "../test/fixtures";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { clipSoundOf, clipSoundText, hasClips, isNoteClip, notesOf, takesNotes } from "./clips";
import { routeOf } from "./routing";
import { createClip, openClip, slotsOf } from "./slots";

const RIFF = clip({ id: 50, notes: [note({ id: 60 })] });
const SOUND = audioClip({ id: 51 });

test("a clip holds either notes or a sound", () => {
  expect(isNoteClip(RIFF)).toBe(true);
  expect(isNoteClip(SOUND)).toBe(false);
  expect(notesOf(RIFF).map(({ id }) => id)).toEqual([60]);
  expect(notesOf(SOUND)).toEqual([]);
});

test("slots belong to tracks and audio tracks, notes only to tracks", () => {
  const roles = ["track", "audio", "return", "group"] as const;
  expect(roles.map((role) => hasClips({ role }))).toEqual([true, true, false, false]);
  expect(roles.map((role) => takesNotes({ role }))).toEqual([true, false, false, false]);
  const song = project({ tracks: [track({ id: 10, clips: [RIFF, null] }), loops([SOUND, null])] });
  expect(song.tracks.map((one) => slotsOf(one, song.scenes).map((slot) => slot.clip?.id))).toEqual([
    [50, undefined],
    [51, undefined],
  ]);
  expect(openClip(song, { track: 90, scene: 1 })?.clip.id).toBe(51);
  // 行き先は 1 つしかないので、オーディオトラックがあっても、行き先の行は出さない。
  expect(routeOf(song.tracks, loops([]))).toBeNull();
});

test("an empty slot of an audio track gets no note clip", () => {
  const song = project({ tracks: [track({ id: 10, clips: [null, null] }), loops([null, null])] });
  expect(createClip({ track: 10, scene: 1 })(song)).toMatchObject({ type: "clip_set" });
  expect(createClip({ track: 90, scene: 1 })(song)).toBeNull();
});

test("the sound of a clip is named by its asset and content", () => {
  const song = project({ assets: [BREAK] });
  expect(clipSoundOf(song, SOUND)).toBe(`${BREAK.id} ${BREAK.source.content.sha256}`);
  expect(clipSoundOf(song, RIFF)).toBeNull();
  expect(clipSoundOf(song, null)).toBeNull();
  expect(clipSoundOf(project({ assets: [] }), SOUND)).toBeNull();
  expect(clipSoundText(song, SOUND)).toBe("4 拍 · break.wav · 1 s · 48 kHz · ステレオ");
});
