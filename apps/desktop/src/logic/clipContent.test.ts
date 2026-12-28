import { expect, test } from "vitest";
import { clip, note, project, track, view } from "../test/fixtures";
import { windowed } from "../test/summary";
import { contentIn, lacks, withContent, type Content } from "./clipContent";

const HOOK = clip({ id: 51, notes: [note({ id: 101 })] });
const SONG = windowed(view({ project: project({ tracks: [track({ clips: [clip({ id: 50 }), HOOK] })] }) }), 50);
const READ: Content = { document: SONG.document, changed_at: 0, clip: HOOK };

test("a view lacks a clip that it has only the summary of", () => {
  expect([50, 51, 99].map((id) => lacks(SONG, id))).toEqual([false, true, false]);
});

test("a view takes in only the content of its own state and document", () => {
  expect(contentIn(windowed(SONG, 51))).toEqual(READ);
  expect(withContent(SONG, READ).project.open).toBe(HOOK);
  expect(withContent(SONG, null)).toBe(SONG);
  expect(withContent(SONG, { ...READ, changed_at: 4 })).toBe(SONG);
  expect(withContent(SONG, { ...READ, document: "a.9" })).toBe(SONG);
});
