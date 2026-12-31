import { expect, test } from "vitest";
import { recoverable, view } from "../test/fixtures";
import type { WhyNotReopened } from "../types";
import { reopeningNote } from "./reopening";

const PATH = "/Music/night.aoto";
const noted = (why: WhyNotReopened) => view({ not_reopened: { path: PATH, why } });

test("a project that was not reopened is named with the reason and its place", () => {
  expect(reopeningNote(view())).toBeNull();
  expect(reopeningNote(noted({ kind: "missing" }))).toBe(
    "前回の「night.aoto」を開いていません: ファイルがありません — /Music/night.aoto",
  );
  expect(reopeningNote(noted({ kind: "unreadable", detail: "not a project" }))).toContain("読めません (not a project)");
  expect(reopeningNote(noted({ kind: "interrupted" }))).toContain("開いている途中で終わりました");
  expect(reopeningNote(noted({ kind: "edited" }))).toContain("先に編集が始まっていた");
  expect(reopeningNote(noted({ kind: "unmarked", detail: "read-only" }))).toContain("書き留められません (read-only)");
});

test("while unsaved work of the same file is left, only the dialog speaks of it", () => {
  const missing = noted({ kind: "missing" });
  expect(reopeningNote({ ...missing, recovery: [recoverable({ path: PATH })] })).toBeNull();
  expect(reopeningNote({ ...missing, recovery: [recoverable({ path: "/Music/other.aoto" })] })).not.toBeNull();
});
