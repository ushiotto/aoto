// 断られた保存のやり直しと、守りの状態の知らせ (src/logic/session.ts)。
import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import {
  fileRequestFor,
  INITIAL_SESSION,
  protectionNotice,
  reportOf,
  sessionReducer,
  type FilePrompts,
  type SessionEvent,
  type SessionState,
} from "./session";

const DOC = "00000000000000a1.0";
const SEEN = { expected_document: DOC, expected_revision: 7 };
const saved = view({ document: DOC, revision: 7, path: "/a.aoto", sequence: "5" });
const later = view({ document: DOC, revision: 8, path: "/a.aoto", sequence: "6" });
const open: SessionState = { ...INITIAL_SESSION, view: saved };

/** 保存先を `path` と答える人。 */
const picking = (path: string): FilePrompts => ({
  confirmDiscard: vi.fn<FilePrompts["confirmDiscard"]>().mockResolvedValue(true),
  pickFileToOpen: vi.fn<FilePrompts["pickFileToOpen"]>().mockResolvedValue(null),
  pickFileToSave: vi.fn<FilePrompts["pickFileToSave"]>().mockResolvedValue(path),
});

const FOUND = { bytes: 12, sha256: "ab".repeat(32) };
const REQUEST = { op: "save", path: "/b.aoto", ...SEEN } as const;
const REFUSAL = { kind: "conflict", message: "there is already a file", found: FOUND } as const;
const CONFLICT = { path: "/b.aoto", found: FOUND };
const NOTICE =
  "ディスクのファイルが変わっていたので、上書きしませんでした: there is already a file — " +
  "同じ場所へもう 1 度保存すると、いまディスクにあるこの版を置き換えます";
const REFUSED: SessionEvent = {
  kind: "failed",
  line: "aoto --live save /b.aoto --expected-document 00000000000000a1.0 --expected-revision 7",
  error: NOTICE,
  dropped: 0,
  conflict: CONFLICT,
};

// 独立レビュー (#89): 保存ダイアログで空いている名前を選んだあとで、ほかの aoto がそこに曲を作ると、
// 「上書きする」印つきの保存が、その曲を消していた。置き換えるのは、断りで見た版だけ。
test("a save refused as a conflict remembers the place and the version that was found", () => {
  const report = reportOf({ sent: true, request: REQUEST, outcome: { ok: false, refusal: REFUSAL }, dropped: 0 });
  // 断りは読み直しにならず、保存先と版を覚える。帯には、もう 1 度保存すると何が起きるかが出る。
  expect(report).toEqual({ event: REFUSED, reload: false });
  expect(sessionReducer(open, REFUSED).last.conflict).toEqual(CONFLICT);
});

test("only a save to the same place again carries the version to replace", async () => {
  await expect(fileRequestFor("save_as", saved, picking("/b.aoto"), CONFLICT)).resolves.toEqual({
    op: "save",
    path: "/b.aoto",
    overwrite: FOUND,
    ...SEEN,
  });
  // 別の場所は、ふつうの保存。何も覚えていなければ、同じ場所でも、ふつうの保存。
  await expect(fileRequestFor("save_as", saved, picking("/c.aoto"), CONFLICT)).resolves.toEqual({
    op: "save",
    path: "/c.aoto",
    ...SEEN,
  });
  await expect(fileRequestFor("save", saved, picking("/b.aoto"), CONFLICT)).resolves.toEqual({
    op: "save",
    path: "/a.aoto",
    ...SEEN,
  });
  await expect(fileRequestFor("save_as", saved, picking("/b.aoto"))).resolves.toEqual(REQUEST);
});

test("the acknowledgement survives a reload and ends with any other operation", () => {
  const refused = sessionReducer(open, REFUSED);
  // 読み直しただけでは、断りは消えない。ほかの操作を挟むと、消える (確かめたのは、その前の話)。
  expect(sessionReducer(refused, { kind: "loaded", view: later }).last.conflict).toEqual(CONFLICT);
  const ran = sessionReducer(refused, { kind: "ran", line: "aoto --live tempo-set 121", view: later, dropped: 0 });
  expect(ran.last.conflict).toBeUndefined();
  const failed = sessionReducer(refused, { kind: "failed", line: "aoto --live undo", error: "nothing", dropped: 0 });
  expect(failed.last.conflict).toBeUndefined();
});

// 置き換える版がない断り (開いていたファイルが消えた)、保存でない依頼の断りは、何も覚えない。
test.each([
  { request: REQUEST, refusal: { kind: "conflict", message: "removed or moved" } },
  { request: { op: "recover", journal: DOC }, refusal: REFUSAL },
  { request: { op: "save", path: null }, refusal: REFUSAL },
  { request: REQUEST, refusal: { kind: "locked", message: "busy" } },
] as const)("a refusal that names no version to replace is not remembered ($refusal.message)", (row) => {
  const report = reportOf({
    sent: true,
    request: row.request,
    outcome: { ok: false, refusal: row.refusal },
    dropped: 0,
  });
  expect(report?.event).not.toHaveProperty("conflict");
});

test("the status bar says so only while unsaved edits are not journalled", () => {
  expect(protectionNotice({ state: "protected" })).toBeNull();
  expect(protectionNotice({ state: "degraded", reason: "no space" })).toEqual({
    text: "未保存の編集を記録できていません",
    reason: "no space",
  });
  expect(protectionNotice({ state: "off", reason: "another aoto app" })).toEqual({
    text: "未保存の編集は記録されません",
    reason: "another aoto app",
  });
});
