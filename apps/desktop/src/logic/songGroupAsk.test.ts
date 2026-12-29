import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { SCALE } from "../test/songGrip";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Project } from "../types";
import { askGroup, isSecondGroup, liveGroupAsked, shownGroup } from "./songGroupAsk";
import { keyAim } from "./songGroupEdit";
import { membersOf } from "./songGroup";

const [FIRST, SECOND] = [placement(1, 0, 4), placement(2, 0, 4)];
const SONG = songProject([FIRST, placement(3, 4, 8)], [SECOND]);
const BOTH = [
  { track: 10, clip: 1 },
  { track: 11, clip: 2 },
];
const aimed = (edit: "duplicate" | "move_next") => {
  const aim = keyAim(SONG, membersOf(SONG, BOTH), edit, SCALE);
  if (aim === null) throw new Error("行き先がありません");
  return aim;
};
const ASKED = askGroup(view({ project: SONG }), "duplicate", aimed("duplicate"), SECOND, {
  scrollTop: 0,
  clientHeight: 100,
});

test("the words stand by the open one and ask for a second press", () => {
  expect(shownGroup(SONG, ASKED)).toMatchObject({ row: 1, start: 4, end: 8, low: true });
  expect(shownGroup(SONG, ASKED).words).toBe("2 個を写す・1 つを消す・もう 1 度押すと決まる");
});

test("it waits as long as the song, the document and the choice are the same", () => {
  const live = (project: Project, chosen = BOTH, document = view().document) =>
    liveGroupAsked(ASKED, { project, document }, chosen);
  expect(live(SONG)).toBe(ASKED);
  // 中身の同じ、新しい曲。
  expect(live(structuredClone(SONG))).toBe(ASKED);
  expect(live(songProject([FIRST, placement(3, 5, 8)], [SECOND]))).toBeNull();
  expect(live(SONG, BOTH.slice(0, 1))).toBeNull();
  expect(live(SONG, [...BOTH.slice(0, 1), { track: 10, clip: 3 }])).toBeNull();
  expect(live(SONG, BOTH, view().document + 1)).toBeNull();
});

test("the second press is the same key to the same place", () => {
  expect(isSecondGroup(ASKED, "duplicate", aimed("duplicate"))).toBe(true);
  expect(isSecondGroup(ASKED, "move_next", aimed("duplicate"))).toBe(false);
  expect(isSecondGroup(ASKED, "duplicate", aimed("move_next"))).toBe(false);
  expect(isSecondGroup(null, "duplicate", aimed("duplicate"))).toBe(false);
});
