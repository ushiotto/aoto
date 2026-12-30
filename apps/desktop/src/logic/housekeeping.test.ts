import { expect, test } from "vitest";
import type { AssetReport, QuarantinedAssets, Request } from "../types";
import { view } from "../test/fixtures";
import {
  amountText,
  doneTexts,
  dueFiles,
  folderHolding,
  housekeepingAfter,
  housekeepingFor,
  quarantineRows,
  unusedIn,
} from "./housekeeping";

const NOW = Date.parse("2026-12-30T00:00:00Z");
const file = (name: string, bytes = 1024) => ({ file: name, bytes });
const batch = (folder: string, at: string, more: Partial<QuarantinedAssets> = {}): QuarantinedAssets => ({
  folder,
  at,
  why: "unused",
  files: [file(`${folder}.wav`)],
  ...more,
});
const REPORT: AssetReport = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
const YOUNG = batch("young", "2026-12-29T00:00:00Z");
const DUE = batch("due", "2026-11-30T00:00:00Z");
const NEARLY = batch("nearly", "2026-11-30T00:00:01Z");
const BROKEN = batch("broken", "", { problem: "no manifest" });
const BROKEN_AND_OLD = batch("broken", DUE.at, { problem: "no manifest" });
const UNUSED: Request = { op: "asset_unused" };

test("only what has been put away for the whole term is due, and never what cannot be read", () => {
  const report = { ...REPORT, quarantine: [YOUNG, DUE, NEARLY, BROKEN, BROKEN_AND_OLD] };
  expect(dueFiles(report, NOW)).toEqual(DUE.files);
});

test("the quarantine is listed newest first, with how long each folder is safe", () => {
  const rows = quarantineRows({ ...REPORT, quarantine: [DUE, BROKEN, YOUNG] }, NOW);
  expect(rows.map(({ folder }) => folder)).toEqual(["young", "due", "broken"]);
  expect(rows.map(({ fate }) => fate)).toEqual([
    "あと 29 日は消えない",
    "期限が来ている。次に隔離するときに消える",
    "読めないので、触りません: no manifest",
  ]);
});

test("what was done is said from the answer, and what cannot be undone is named", () => {
  expect(doneTexts(REPORT)).toEqual([]);
  const done = { ...REPORT, moved_to: "q", unused: [file("a"), file("b")], removed: [file("c")] };
  expect(doneTexts(done)).toEqual([
    "2 ファイル、2.0 KiB を隔離した",
    "期限の来た 1 ファイル、1.0 KiB を消した (戻せない)",
  ]);
  expect(unusedIn(done)).toEqual([]);
  expect(unusedIn({ ...REPORT, unused: [file("a")] })).toEqual([file("a")]);
  expect(doneTexts({ ...REPORT, restored: [file("a")] })).toEqual(["1 ファイル、1.0 KiB を戻した"]);
});

test("a missing file is found in the folder that holds it", () => {
  const report = { ...REPORT, quarantine: [YOUNG, DUE] };
  expect(folderHolding(report, "due.wav")).toBe("due");
  expect(folderHolding(report, "other.wav")).toBeNull();
  expect(folderHolding(report, null)).toBeNull();
});

test("an answer is kept for its document, its place and its revision", () => {
  const answer = view({ asset_report: REPORT });
  const kept = housekeepingAfter(null, UNUSED, answer);
  expect(housekeepingFor(kept, answer)?.report).toBe(REPORT);
  expect(housekeepingFor(kept, { ...answer, revision: answer.revision + 1 })).toBeNull();
  expect(housekeepingFor(kept, { ...answer, path: "/tmp/other.aoto" })).toBeNull();
});

test("an answer that is asked for later belongs to what it was about", () => {
  const of = { document: "00000000000000ff", path: null, revision: 3 };
  const late = view({ asset_report: REPORT, result_of: of });
  expect(housekeepingAfter(null, UNUSED, late)?.of).toEqual(of);
});

test("files that arrive make the list old; other requests do not", () => {
  const kept = housekeepingAfter(null, UNUSED, view({ asset_report: REPORT }));
  expect(housekeepingAfter(kept, { op: "asset_verify" }, view({ asset_report: REPORT }))).toBe(kept);
  const collect: Request = { op: "asset_collect", folder: "/tmp/a.assets" };
  expect(housekeepingAfter(kept, collect, view())).toBeNull();
});

test("an amount is a count and a size", () => {
  expect(amountText([file("a", 1024 ** 2), file("b", 1024 ** 2)])).toBe("2 ファイル、2.0 MiB");
});
