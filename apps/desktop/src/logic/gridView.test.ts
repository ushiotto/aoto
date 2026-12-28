import { expect, test } from "vitest";
import { clip, note, playhead, project, track, view } from "../test/fixtures";
import { recording } from "../test/recordingScene";
import { gridView, sameGrid } from "./gridView";

const SONG = project({ tracks: [track({ clips: [clip({ notes: [note()] }), null] })] });
const SEEN = view({ project: SONG });

test("the content of the open clip is not for the grid, so its arrival is nothing new there", () => {
  expect(SEEN.project.open).toBeDefined();
  expect(gridView(SEEN).project.open).toBeUndefined();
  const { open: _, ...unread } = SONG;
  expect(sameGrid(gridView(SEEN), gridView({ ...SEEN, project: unread }))).toBe(true);
});

test("everything else in a view is", () => {
  const now = gridView(SEEN);
  for (const changed of [
    { ...SEEN, playhead: playhead({ rolling: true }) },
    { ...SEEN, sequence: "1" },
    { ...SEEN, recording: recording() },
    { ...SEEN, project: { ...SONG, tracks: [...SONG.tracks] } },
  ]) {
    expect(sameGrid(now, gridView(changed))).toBe(false);
    expect(sameGrid(gridView(changed), now)).toBe(false);
  }
});
