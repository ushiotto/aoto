import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import type { View } from "../types";
import {
  fileRequestFor,
  fileShortcut,
  INITIAL_SESSION,
  protectionNotice,
  reportOf,
  sessionReducer,
  type FilePrompts,
  type SessionState,
} from "./session";

const AT = { track: 10, scene: 1 };
const DOC = "00000000000000a1.0";
const NEXT_DOC = "00000000000000a1.1";
const shown = view({ sequence: "5" });
const open: SessionState = { view: shown, last: { line: "aoto --live show" }, waiting: null, selected: AT };
/** `open` の表示より `steps` だけ新しい表示。 */
const later = (steps: number, overrides: Partial<View> = {}) => view({ sequence: String(5 + steps), ...overrides });

test("a loaded project is shown without touching the last command", () => {
  const loaded = view();
  expect(sessionReducer(INITIAL_SESSION, { kind: "loaded", view: loaded })).toEqual({
    ...INITIAL_SESSION,
    view: loaded,
  });
});

test("a command that ran replaces the view and becomes the last command", () => {
  const next = later(1, { dirty: true });
  expect(sessionReducer(open, { kind: "ran", line: "aoto --live undo", view: next, dropped: 0 })).toEqual({
    view: next,
    last: { line: "aoto --live undo" },
    waiting: null,
    selected: AT,
  });
});

test("a failed command keeps the view and records the error", () => {
  const failed = sessionReducer(open, {
    kind: "failed",
    line: "aoto --live tempo-set 0",
    error: "out of range",
    dropped: 0,
  });
  expect(failed.view).toBe(open.view);
  expect(failed.last).toEqual({ line: "aoto --live tempo-set 0", error: "out of range" });
  expect(failed.selected).toEqual(AT);
});

test("external commands are marked and keep the open clip", () => {
  const next = sessionReducer(open, {
    kind: "external",
    view: later(1),
    request: { op: "dispatch", command: { type: "undo" } },
  });
  expect(next.last).toEqual({ line: "aoto --live undo", external: true });
  expect(next.selected).toEqual(AT);
});

// レビュー (#77、#84): 届いた順に置き換えていたので、応答と external_change が逆の順で届くと、古い表示が残っていた。
test("answers that arrive in the reverse order leave the newest view on screen", () => {
  const mine = later(1, { project: { ...shown.project, tempo: 121 } });
  const theirs = later(2, { project: { ...shown.project, tempo: 140 } });
  const external = { kind: "external", view: theirs, request: { op: "new" } } as const;
  const ran = { kind: "ran", line: "aoto --live tempo-set 121", view: mine, dropped: 0 } as const;

  const inOrder = sessionReducer(sessionReducer(open, ran), external);
  const reversed = sessionReducer(sessionReducer(open, external), ran);
  expect(reversed.view).toBe(theirs);
  expect(reversed).toEqual(inOrder);
  // 捨てた応答は、下の帯にも出さない (いちばん新しい操作が出たまま)。
  expect(reversed.last).toEqual({ line: "aoto --live new", external: true });
});

test("a view that is not newer than the one on screen changes nothing at all", () => {
  for (const sequence of ["5", "4", "0"]) {
    const stale = view({ sequence, dirty: true, project: { ...shown.project, tempo: 99 } });
    expect(sessionReducer(open, { kind: "loaded", view: stale })).toBe(open);
    expect(sessionReducer(open, { kind: "ran", line: "aoto --live undo", view: stale, dropped: 0 })).toEqual(open);
    expect(sessionReducer(open, { kind: "external", view: stale, request: { op: "new" } })).toBe(open);
  }
});

test("a save is newer although no revision moved", () => {
  const dirty: SessionState = { ...open, view: view({ sequence: "5", revision: 3, dirty: true }) };
  const saved = later(1, { revision: 3, dirty: false, path: "/a.aoto" });
  expect(sessionReducer(dirty, { kind: "ran", line: "aoto --live save /a.aoto", view: saved, dropped: 0 }).view).toBe(
    saved,
  );
});

test("a late answer about the previous document is dropped, whatever its revision", () => {
  // 新規のあとの文書 (revision 0) を表示している。前の文書の revision 50 への応答が、遅れて届く。
  const current: SessionState = { ...open, view: later(3, { document: NEXT_DOC, revision: 0 }), selected: null };
  const late = later(1, { document: DOC, revision: 50, runtime: { revision: 9, playing: [] } });
  expect(sessionReducer(current, { kind: "ran", line: "aoto --live undo", view: late, dropped: 0 })).toEqual(current);
  expect(sessionReducer(current, { kind: "loaded", view: late })).toBe(current);
});

test("another document closes the open clip, the same document keeps it", () => {
  const replaced = later(1, { document: NEXT_DOC });
  expect(sessionReducer(open, { kind: "external", view: replaced, request: { op: "new" } }).selected).toBeNull();
  expect(
    sessionReducer(open, { kind: "ran", line: "aoto --live open /a.aoto", view: replaced, dropped: 0 }).selected,
  ).toBeNull();
  // 読み直しで別の文書だと分かったとき (CLI が替えたあとの通知より先に届いた) も閉じる。
  expect(sessionReducer(open, { kind: "loaded", view: replaced }).selected).toBeNull();

  const saved = later(1, { path: "/a.aoto" });
  expect(
    sessionReducer(open, { kind: "ran", line: "aoto --live save /a.aoto", view: saved, dropped: 0 }).selected,
  ).toEqual(AT);
  const edited = { kind: "external", view: later(1), request: { op: "save", path: null } } as const;
  expect(sessionReducer(open, edited).selected).toEqual(AT);
});

test("selecting a slot opens it", () => {
  expect(sessionReducer(INITIAL_SESSION, { kind: "selected", at: AT }).selected).toEqual(AT);
});

test("only ⌘S, ⇧⌘S and ⌘O are file shortcuts", () => {
  const press = { key: "s", metaKey: true, altKey: false, ctrlKey: false, shiftKey: false };
  expect(fileShortcut(press)).toBe("save");
  expect(fileShortcut({ ...press, key: "S", shiftKey: true })).toBe("save_as");
  expect(fileShortcut({ ...press, key: "o" })).toBe("open");
  expect(fileShortcut({ ...press, key: "o", shiftKey: true })).toBeNull();
  expect(fileShortcut({ ...press, metaKey: false })).toBeNull();
  expect(fileShortcut({ ...press, altKey: true })).toBeNull();
  expect(fileShortcut({ ...press, ctrlKey: true })).toBeNull();
  expect(fileShortcut({ ...press, key: "n" })).toBeNull();
});

function prompts(answers: { discard?: boolean; open?: string | null; save?: string | null } = {}): FilePrompts {
  return {
    confirmDiscard: vi.fn<FilePrompts["confirmDiscard"]>().mockResolvedValue(answers.discard ?? true),
    pickFileToOpen: vi.fn<FilePrompts["pickFileToOpen"]>().mockResolvedValue(answers.open ?? null),
    pickFileToSave: vi.fn<FilePrompts["pickFileToSave"]>().mockResolvedValue(answers.save ?? null),
  };
}

/** 確かめたときに見ていた文書と revision。どのファイル操作にも、前提として付く。 */
const SEEN = { expected_document: DOC, expected_revision: 7 };
const seen = (overrides: Partial<View> = {}) => view({ document: DOC, revision: 7, ...overrides });

test("new and open ask before discarding unsaved changes", async () => {
  const dirty = seen({ dirty: true });
  const declined = prompts({ discard: false });
  await expect(fileRequestFor("new", dirty, declined)).resolves.toBeNull();
  await expect(fileRequestFor("open", dirty, declined)).resolves.toBeNull();
  expect(declined.pickFileToOpen).not.toHaveBeenCalled();

  await expect(fileRequestFor("new", dirty, prompts())).resolves.toEqual({ op: "new", ...SEEN });

  const clean = prompts({ open: "/a.aoto" });
  await expect(fileRequestFor("open", seen(), clean)).resolves.toEqual({ op: "open", path: "/a.aoto", ...SEEN });
  expect(clean.confirmDiscard).not.toHaveBeenCalled();
});

// レビュー (#79): 「捨ててよいか」はダイアログの前にしか確かめていなかった。ファイルを選んでいるあいだの CLI の編集を、
// 確認なしに捨てられた。確かめたときの文書と revision を依頼に添えるので、違っていればアプリが断る。
test("what was confirmed is what the request expects, however long the dialogs take", async () => {
  const confirmed = seen({ dirty: true });
  const slow = prompts({ open: "/other.aoto" });
  const request = await fileRequestFor("open", confirmed, slow);
  expect(request).toEqual({ op: "open", path: "/other.aoto", expected_document: DOC, expected_revision: 7 });
});

test("open and save stop when the file dialog is cancelled", async () => {
  await expect(fileRequestFor("open", seen(), prompts())).resolves.toBeNull();
  await expect(fileRequestFor("save", seen(), prompts())).resolves.toBeNull();
});

test("save names the file it saw, save as always asks", async () => {
  const saved = seen({ path: "/a.aoto" });
  const untouched = prompts();
  // 「いま開いているファイルに」とは頼まない: 別のクライアントが保存先を変えていても、見ていたファイルに書く。
  await expect(fileRequestFor("save", saved, untouched)).resolves.toEqual({ op: "save", path: "/a.aoto", ...SEEN });
  expect(untouched.pickFileToSave).not.toHaveBeenCalled();

  const asked = prompts({ save: "/b.aoto" });
  // 選んだ場所にファイルがあるかどうかを、画面は知らない (選んだあとで、ほかの誰かが作ることもある)。だから、
  // 「上書きする」とは言わずに送る: そこにファイルがあれば、アプリが何も書かずに断る。
  await expect(fileRequestFor("save_as", saved, asked)).resolves.toEqual({ op: "save", path: "/b.aoto", ...SEEN });
  expect(asked.pickFileToSave).toHaveBeenCalledExactlyOnceWith("/a.aoto");
  await expect(fileRequestFor("save", seen(), prompts({ save: "/c.aoto" }))).resolves.toEqual({
    op: "save",
    path: "/c.aoto",
    ...SEEN,
  });
});

// 独立レビュー (#89): 保存ダイアログで空いている名前を選んだあとで、ほかの aoto がそこに曲を作ると、
// 「上書きする」印つきの保存が、その曲を消していた。置き換えるのは、断りで見た版だけ。
test("a save refused as a conflict is repeated for that place only, carrying the version that was found", async () => {
  const found = { bytes: 12, sha256: "ab".repeat(32) };
  const request = { op: "save", path: "/b.aoto", ...SEEN } as const;
  const refusal = { kind: "conflict", message: "there is already a file", found } as const;
  const report = reportOf({ sent: true, request, outcome: { ok: false, refusal }, dropped: 0 });
  // 断りは読み直しにならず、保存先と版を覚える。帯には、もう 1 度保存すると何が起きるかが出る。
  expect(report?.reload).toBe(false);
  if (report?.event.kind !== "failed") throw new Error("断りになるはず");
  expect(report.event.conflict).toEqual({ path: "/b.aoto", found });
  expect(report.event.error).toBe(
    "ディスクのファイルが変わっていたので、上書きしませんでした: there is already a file — " +
      "同じ場所へもう 1 度保存すると、いまディスクにあるこの版を置き換えます",
  );
  const refused = sessionReducer(open, report.event);
  const acknowledged = refused.last.conflict ?? null;
  expect(acknowledged).toEqual({ path: "/b.aoto", found });

  // 同じ場所へのもう 1 度の保存だけが、その版を置き換える依頼になる。別の場所は、ふつうの保存。
  const saved = seen({ path: "/a.aoto" });
  await expect(fileRequestFor("save_as", saved, prompts({ save: "/b.aoto" }), acknowledged)).resolves.toEqual({
    op: "save",
    path: "/b.aoto",
    overwrite: found,
    ...SEEN,
  });
  await expect(fileRequestFor("save_as", saved, prompts({ save: "/c.aoto" }), acknowledged)).resolves.toEqual({
    op: "save",
    path: "/c.aoto",
    ...SEEN,
  });
  await expect(fileRequestFor("save", saved, prompts(), acknowledged)).resolves.toEqual({
    op: "save",
    path: "/a.aoto",
    ...SEEN,
  });
  // 読み直しただけでは、断りは消えない。ほかの操作を挟むと、消える (確かめたのは、その前の話)。
  expect(sessionReducer(refused, { kind: "loaded", view: later(1) }).last.conflict).toEqual(acknowledged);
  const ran = sessionReducer(refused, { kind: "ran", line: "aoto --live tempo-set 121", view: later(1), dropped: 0 });
  expect(ran.last.conflict).toBeUndefined();
  const failed = sessionReducer(refused, { kind: "failed", line: "aoto --live undo", error: "nothing", dropped: 0 });
  expect(failed.last.conflict).toBeUndefined();

  // 置き換える版がない断り (開いていたファイルが消えた)、保存でない依頼の断りは、何も覚えない。
  const gone = { kind: "conflict", message: "removed or moved" } as const;
  for (const delivery of [
    { sent: true, request, outcome: { ok: false, refusal: gone }, dropped: 0 },
    { sent: true, request: { op: "recover", journal: DOC }, outcome: { ok: false, refusal }, dropped: 0 },
  ] as const) {
    const event = reportOf(delivery)?.event;
    expect(event?.kind === "failed" && event.conflict === undefined).toBe(true);
  }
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
