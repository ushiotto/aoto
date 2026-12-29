import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { SCALE } from "../test/songGrip";
import { withLine } from "../test/songLines";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Project } from "../types";
import {
  aimed,
  aimOf,
  askAgain,
  harmlessly,
  isSecond,
  liveAsked,
  shownAsked,
  splitAt,
  type Asked,
  type KeyEdit,
} from "./songKeyEdit";

const FIRST = [placement(1, 0, 4), placement(2, 4, 12), placement(3, 20, 24)];
const SONG = songProject(FIRST, [placement(4, 0, 4)]);
const aim = (own: number, edit: KeyEdit, song: Project = SONG) => aimOf(song, { clip: own }, edit, SCALE);
const sentBy = (own: number, edit: KeyEdit) => {
  const now = aim(own, edit);
  return now && aimed(now);
};
const ask = (own: number, edit: KeyEdit) => {
  const now = aim(own, edit);
  return now && askAgain(view({ project: SONG }), now, null);
};
const on = (own: number) => ({ track: { id: 10 }, placement: { clip: own } });

test("each key sends one command, on what is chosen", () => {
  expect(sentBy(3, "duplicate")).toEqual({ type: "arrange_duplicate", ...on(3), at: null });
  expect(sentBy(3, "move_back")).toEqual({ type: "arrange_move", ...on(3), start: 16, to_track: null });
  expect(sentBy(3, "move_down")).toEqual({ type: "arrange_move", ...on(3), start: 20, to_track: { id: 11 } });
  expect(sentBy(3, "start_back")).toEqual({ type: "arrange_trim", ...on(3), start: 16, end: 24 });
  expect(sentBy(3, "end_next")).toEqual({ type: "arrange_trim", ...on(3), start: 20, end: 28 });
});

test("nothing is aimed at when there is nothing to do or nothing chosen", () => {
  expect([
    aim(1, "move_back"),
    aim(1, "move_up"),
    aim(1, "end_back"),
    aim(1, "start_back"),
    aim(9, "duplicate"),
  ]).toEqual([null, null, null, null, null]);
});

test("it is harmless only when nothing is cut and no line can go; a copy cuts, but never its own source", () => {
  expect(aim(1, "duplicate")).toMatchObject({ harmless: false, landing: { cuts: [{ own: FIRST[1] }] } });
  expect([aim(3, "duplicate")?.harmless, aim(2, "move_next")?.harmless, aim(2, "move_back")?.harmless]).toEqual([
    true,
    true,
    false,
  ]);
  // 別のトラックへ: 消える線があるときだけ。
  expect(aim(3, "move_down")?.harmless).toBe(true);
  expect(aim(3, "move_down", withLine(SONG, 3))?.harmless).toBe(false);
  expect(harmlessly({ clip: 3 }, "move_down", SCALE)(withLine(SONG, 3))).toBeNull();
});

test("a harmless one is made from the song at the moment it is sent, and never cuts", () => {
  const next = harmlessly({ clip: 2 }, "move_next", SCALE);
  expect(next(SONG)).toMatchObject({ start: 8 });
  expect(next(songProject([placement(2, 8, 16)]))).toMatchObject({ start: 12 });
  expect(next(songProject([placement(2, 8, 16), placement(5, 16, 20)]))).toBeNull();
  expect(next(songProject([]))).toBeNull();
  const copy = harmlessly({ track: 10, start: 24 }, "duplicate", SCALE);
  expect(copy(SONG)).toBeNull();
  expect(copy(songProject([placement(8, 24, 28)]))).toMatchObject({ placement: { clip: 8 } });
});

const second = (asked: Asked | null, own: number, edit: KeyEdit) => {
  const now = aim(own, edit);
  return now && isSecond(asked, now);
};
test("the second press is the same key with the same place", () => {
  const asked = ask(2, "move_back");
  expect([second(asked, 2, "move_back"), second(asked, 2, "start_back"), second(null, 2, "move_back")]).toEqual([
    true,
    false,
    false,
  ]);
  // 同じキーでも、行き先が違えば、まだ見せていない。
  expect(second(ask(3, "move_back"), 2, "move_back")).toBe(false);
  // 行き先が同じでも、別のキーなら、することが違う。
  const copy = ask(1, "duplicate");
  expect([copy].map((one) => one?.landing.start)).toEqual([4]);
  expect(second(copy, 1, "move_next")).toBe(false);
});

const lives = (document: string, song: Project, own: number | null) => {
  const asked = ask(3, "move_down");
  return asked && liveAsked(asked, document, song.tracks, own) === asked;
};
test("the wait ends with the document, the choice, and the songs it touches", () => {
  const doc = view().document;
  expect([lives(doc, SONG, 3), lives("other", SONG, 3), lives(doc, SONG, 2), lives(doc, SONG, null)]).toEqual([
    true,
    false,
    false,
    false,
  ]);
  expect(lives(doc, songProject(FIRST.slice(1), [placement(4, 0, 4)]), 3)).toBe(false);
  expect(lives(doc, songProject(FIRST, []), 3)).toBe(false);
  expect(lives(doc, { ...SONG, tracks: SONG.tracks.slice(0, 1) }, 3)).toBe(false);
});

const shownIn = (clientHeight: number) => {
  const now = aim(1, "duplicate");
  return now && shownAsked(SONG, askAgain(view({ project: SONG }), now, { scrollTop: 0, clientHeight }));
};
test("while it waits, the words say what goes and that one more press does it; low rows have them above", () => {
  expect([shownIn(500), shownIn(60)]).toMatchObject([
    { words: "1 つを切る・もう 1 度押すと決まる", row: 0, low: false },
    { row: 0, low: true },
  ]);
});

const splitOf = (beat: number, own = 2) => {
  const { explained, refusal } = splitAt(own, beat);
  return [explained(SONG), refusal(SONG)?.slice(0, 4) ?? null];
};
test("a split is at the beat itself, inside with room on both sides; elsewhere it says why", () => {
  expect(splitOf(6.37)).toEqual([{ type: "arrange_split", ...on(2), at: 6.37 }, null]);
  expect([splitOf(4), splitOf(4.01), splitOf(12), splitOf(11.99), splitOf(15)]).toEqual(
    Array.from({ length: 5 }, () => [null, "再生位置"]),
  );
  expect(splitOf(6, 9)).toEqual([null, null]);
});
