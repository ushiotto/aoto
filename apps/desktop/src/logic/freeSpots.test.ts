import { expect, test } from "vitest";
import { clipsIn, project, scenesOf, track } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { freeNotes, freeScenes } from "./freeSpots";

test("empty slots are counted from the scene down, and none from a scene that is gone", () => {
  const scenes = scenesOf(4);
  const own = track({ role: "audio", clips: clipsIn(scenes, [1, 3]) });
  const song = project({ scenes, tracks: [own] });
  expect([1, 3, 4, 9].map((from) => freeScenes(song, own, from))).toEqual([[2, 4], [4], [4], []]);
});

test("free notes are counted upward to the last note, as far as the track has room for pads", () => {
  expect(freeNotes(drumTrack([padOn(20, 126, null)]), 125)).toEqual([125, 127]);
  const held = Array.from({ length: 63 }, (_, note) => padOn(100 + note, note, null));
  expect(freeNotes(drumTrack(held), 0)).toEqual([63]);
  expect(freeNotes(drumTrack([...held, padOn(300, 80, null)]), 0)).toEqual([]);
});
