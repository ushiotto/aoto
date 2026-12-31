import { expect, test } from "vitest";
import { BREAK } from "../test/clipFixtures";
import { project, track, view } from "../test/fixtures";
import type { Asset, Job, TableCutReport, View } from "../types";
import {
  askTable,
  cutObjection,
  cutTable,
  fadeLabel,
  FADES,
  FIRST_CUT,
  marksOf,
  marksPath,
  marksText,
  parseCount,
  questionOf,
  recut,
  reportOn,
  soundName,
  type CutChoices,
  whyCutWaits,
} from "./tableCut";

const TRACK = track({ id: 7 });
const showing = (sound: Asset): View => view({ project: project({ tracks: [TRACK], assets: [sound] }) });
const VIEW = showing(BREAK);
const CHOSEN = recut(FIRST_CUT, { source: { type: "asset", asset: { id: BREAK.id } } });
const LOOSE = recut(FIRST_CUT, { source: { type: "file", path: "/tmp/a.wav" } });

const UNSEEN = {};

test("asking changes nothing and brings the picture; cutting is the same order without the question", () => {
  const order = { source: CHOSEN.source, track: { id: 7 }, cycle: { type: "pitch" }, waves: 64, fade: 0.125 };
  expect(askTable(VIEW, TRACK, CHOSEN)).toEqual({
    op: "table_cut",
    order: { ...order, dry_run: true, outline: true },
    expected_document: VIEW.document,
  });
  expect(cutTable(TRACK, CHOSEN, UNSEEN, VIEW, VIEW)).toEqual({
    op: "table_cut",
    order,
    expected_document: VIEW.document,
    expected_revision: VIEW.revision,
  });
});

test("the range and the length of a cycle go along when they are chosen", () => {
  const own = recut(LOOSE, { way: "note", note: 33, start: 5, end: 900 });
  expect(askTable(VIEW, TRACK, own)?.order).toMatchObject({ cycle: { type: "note", note: 33 }, start: 5, end: 900 });
  expect(askTable(VIEW, TRACK, { ...own, way: "frames", frames: 600 })?.order.cycle).toEqual({
    type: "frames",
    frames: 600,
  });
});

test.each<[string, Partial<CutChoices>, string]>([
  ["no sound", { source: null }, "先に"],
  ["no wave", { waves: 0 }, "1〜256"],
  ["too many waves", { waves: 257 }, "1〜256"],
  ["a cycle too short", { way: "frames", frames: 1 }, "2〜8192"],
  ["a cycle too long", { way: "frames", frames: 8193 }, "2〜8192"],
  ["a note that is none", { way: "note", note: 128 }, "0〜127"],
  ["an empty range", { start: 9, end: 9 }, "範囲"],
])("%s cannot be asked or cut, and the reason is said", (_, change, why) => {
  const own = { ...CHOSEN, ...change };
  expect(cutObjection(own)).toContain(why);
  expect(askTable(VIEW, TRACK, own)).toBeNull();
  expect(cutTable(TRACK, own, UNSEEN, VIEW, VIEW)).toBeNull();
});

test("a number of another way is not in the way", () => {
  expect(cutObjection({ ...CHOSEN, frames: 0 })).toBeNull();
});

test("another sound takes the range back to its ends, another value keeps it", () => {
  const own = recut(CHOSEN, { start: 5, end: 900 });
  expect(recut(own, { waves: 3 })).toMatchObject({ waves: 3, start: 5, end: 900 });
  expect(recut(own, { source: LOOSE.source })).toMatchObject({ start: null, end: null });
});

test("an answer belongs to its choices, and to the content of the sound", () => {
  const asked = questionOf(VIEW, CHOSEN);
  expect(questionOf({ ...VIEW, revision: VIEW.revision + 1 }, { ...CHOSEN, frames: 3 })).toBe(asked);
  const changes: Partial<CutChoices>[] = [{ waves: 3 }, { fade: 0 }, { start: 1 }, { end: 1 }, { way: "frames" }];
  for (const change of changes) expect(questionOf(VIEW, { ...CHOSEN, ...change })).not.toBe(asked);
  const replaced = { ...BREAK, source: { ...BREAK.source, content: { bytes: 1, sha256: "b" } } };
  expect(questionOf(showing(replaced), CHOSEN)).not.toBe(asked);
});

const wave = { start: 0, frames: 100, unpitched: false, closed: true };
const REPORT: TableCutReport = {
  name: "a.wav",
  sample_rate: 48_000,
  mixed: false,
  frames: 1000,
  start: 0,
  end: 1000,
  cycle: { type: "pitch" },
  fade: 0.125,
  waves: [wave, { ...wave, start: 250, unpitched: true }, { ...wave, start: 900, closed: false }],
};

test("the marks stand where the waves begin, and the words count what is special", () => {
  expect(marksOf(REPORT)).toEqual([
    { at: 0, unpitched: false, open: false },
    { at: 0.25, unpitched: true, open: false },
    { at: 0.9, unpitched: false, open: true },
  ]);
  expect(marksText({ ...REPORT, waves: [wave] })).toBe("波形 1 個");
  expect(marksText({ ...REPORT, mixed: true })).toMatch(
    /^波形 3 個 · 1 個は、高さ.* · 1 個は、つなぎ目.* · 左右は平均する$/u,
  );
});

test("another job is named while the panel waits for it", () => {
  const job: Job = { id: "1.1", kind: "bounce", state: "running", done_bytes: 0 };
  expect(whyCutWaits(null)).toBeNull();
  expect(whyCutWaits(job)).toBe("「トラックのバウンス」が終わるのを待っています");
});

test("the marks are drawn apart: a short one without a pitch, a foot under an open seam", () => {
  const marks = marksOf(REPORT);
  expect(marksPath(marks, "pitched")).toBe("M0 0V24M900 0V24");
  expect(marksPath(marks, "unpitched")).toBe("M250 0V12");
  expect(marksPath(marks, "open")).toBe("M900 85V100");
});

test("the picture of another sound is not shown under the one that is chosen", () => {
  const answer = { question: questionOf(VIEW, CHOSEN), report: REPORT };
  expect(reportOn(answer, VIEW, { ...CHOSEN, waves: 3 })).toBe(REPORT);
  expect(reportOn(answer, VIEW, LOOSE)).toBeNull();
  expect(reportOn(null, VIEW, CHOSEN)).toBeNull();
});

test("a sound is named by its file, and a typed number is whole or nothing", () => {
  expect(soundName("/sounds/saw.wav")).toBe("saw.wav");
  expect([" 64 ", "0", "-1", "1.5", ""].map((typed) => parseCount(typed))).toEqual([64, 0, null, null, null]);
  expect(FADES.slice(0, 3).map((fade) => fadeLabel(fade))).toEqual([
    "つなぎ目は開いたまま",
    "つなぎ目 1/16",
    "つなぎ目 1/8",
  ]);
});

test("a file is cut only as it was read for the answer, and a sound of the project needs no token", () => {
  const read = { seen: "token" };
  expect(cutTable(TRACK, LOOSE, read, VIEW, VIEW)).toMatchObject({
    order: { source: { type: "file", seen: "token" } },
  });
  expect(cutTable(TRACK, CHOSEN, read, VIEW, VIEW)).toMatchObject({ order: { source: CHOSEN.source } });
  expect(askTable(VIEW, TRACK, LOOSE)?.order.source).toEqual(LOOSE.source);
});
