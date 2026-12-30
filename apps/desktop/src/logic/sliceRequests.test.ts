import { expect, test } from "vitest";
import { BREAK, loops } from "../test/clipFixtures";
import { changedIn, heldLines } from "../test/sliceLinesFixture";
import { contentOf, isNoteClip } from "./clips";
import { withLine } from "./sliceLines";
import { askSlices, byStart, canSlice, cutSlices, hearPart, muteOriginal } from "./sliceRequests";

const SEEN = changedIn({});
const PLACE = { track: { id: 90 }, scene: { id: 1 } };
const EXPECTED = { expected_document: SEEN.document };

/** 音を `change` に替えたクリップの、はじめの頼み方。 */
function start(change: object) {
  const seen = changedIn(change);
  const clip = contentOf(seen.project, 51);
  if (clip === null || isNoteClip(clip)) throw new Error("音のクリップではありません");
  return canSlice(seen, clip) ? byStart(seen, clip, BREAK) : null;
}

test("asking and hearing name the slot and the document, but no revision: they change nothing", () => {
  expect(askSlices(SEEN, 51, { type: "hits" })).toEqual({
    op: "clip_slice",
    order: { ...PLACE, by: { type: "hits" }, dry_run: true },
    ...EXPECTED,
  });
  expect(hearPart(SEEN, 51, { start: 5, end: 9 }, true)).toEqual({
    op: "clip_hear",
    ...PLACE,
    start: 5,
    end: 9,
    over: true,
    ...EXPECTED,
  });
  expect([askSlices(SEEN, 99, { type: "hits" }), hearPart(SEEN, 99, { start: 0, end: 1 }, false)]).toEqual([
    null,
    null,
  ]);
});

test("the cut goes against the state just read, and not when the clip is another by then", () => {
  const held = withLine(heldLines([0]), 9);
  expect(cutSlices(held, SEEN, { ...SEEN, revision: 4 })).toEqual({
    op: "clip_slice",
    order: { ...PLACE, by: { type: "at", frames: [9] } },
    ...EXPECTED,
    expected_revision: 4,
  });
  expect(cutSlices(held, SEEN, changedIn({ start: 7 }))).toBeNull();
  expect(cutSlices(held, SEEN, changedIn({}, null)), "中身が分からない").toBeNull();
});

test("a clip that starts inside of its sound is asked for from there", () => {
  expect([start({ start: 700 }), start({ region: { start: 50_000, end: 60_000 } })]).toEqual([
    { type: "at", frames: [700] },
    { type: "at", frames: [0] },
  ]);
});

test("the original is muted once, and only while it is there", () => {
  const { project } = SEEN;
  const own = loops([]);
  const muted = { ...project, tracks: [{ ...own, strip: { ...own.strip, muted: true } }] };
  expect(muteOriginal(own)(project)).toEqual({ type: "track_set_mute", track: { id: 90 }, muted: true });
  expect([muteOriginal(own)(muted), muteOriginal(own)({ ...project, tracks: [] })]).toEqual([null, null]);
});
