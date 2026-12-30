import { expect, test } from "vitest";
import type { AssetReport, Request } from "../types";
import { view } from "../test/fixtures";
import { NO_FILE_NOTES, noted, notesUnder } from "./sessionFiles";

const LEFT = { from: "/tmp/old.assets", files: [{ file: "a.wav", reason: "gone" }] };
const SAVE: Request = { op: "save", path: null };
const COLLECT: Request = { op: "asset_collect", folder: LEFT.from };
const REPORT: AssetReport = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
const shown = { ...NO_FILE_NOTES, view: view() };
const left = noted(shown, SAVE, view({ left_behind: LEFT }));

test("files left behind are kept with the document they belong to", () => {
  expect(left.behind).toEqual({ ...LEFT, document: view().document });
  expect(notesUnder(left, view({ revision: 9 })).behind).toBe(left.behind);
  expect(notesUnder(left, view({ document: "00000000000000ff" })).behind).toBeNull();
});

test("only a request that copies files takes the note away", () => {
  expect(noted(left, { op: "asset_unused" }, view()).behind).toBe(left.behind);
  expect(noted(left, COLLECT, view()).behind).toBeNull();
  expect(noted(left, COLLECT, view({ left_behind: { ...LEFT, files: [] } })).behind?.files).toEqual([]);
});

test("an answer that says nothing about files changes nothing", () => {
  expect(noted(shown, undefined, view({ left_behind: LEFT }))).toBe(shown);
  expect(noted(shown, { op: "asset_verify" }, view())).toBe(shown);
});

test("the answer of the housekeeping is kept", () => {
  expect(noted(shown, { op: "asset_unused" }, view({ asset_report: REPORT })).tidied?.report).toBe(REPORT);
});
