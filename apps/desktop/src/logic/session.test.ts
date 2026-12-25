import { expect, test, vi } from "vitest";
import { runtime, view } from "../test/fixtures";
import type { Protection, View } from "../types";
import {
  FILE_ACTIONS,
  fileRequestFor,
  INITIAL_SESSION,
  sessionReducer,
  type FilePrompts,
  type SessionState,
} from "./session";

const AT = { track: 10, scene: 1 };
const DOC = "00000000000000a1.0";
const NEXT_DOC = "00000000000000a1.1";
const shown = view({ sequence: "5" });
const open: SessionState = {
  ...INITIAL_SESSION,
  view: shown,
  last: { line: "aoto --live show" },
  waiting: null,
  selected: AT,
};
/** `open` の表示より `steps` だけ新しい表示。 */
const later = (steps: number, overrides: Partial<View> = {}) => view({ sequence: String(5 + steps), ...overrides });

test("a loaded project is shown without touching the last command", () => {
  const loaded = view();
  expect(sessionReducer(INITIAL_SESSION, { kind: "loaded", view: loaded })).toEqual({
    ...INITIAL_SESSION,
    view: loaded,
  });
});

test("a sample that finished loading updates the view and leaves the last command", () => {
  const ran = sessionReducer(open, { kind: "ran", line: "aoto --live undo", view: later(1), dropped: 0 });
  const next = sessionReducer(ran, { kind: "samples", view: later(2) });
  expect(next.view).toEqual(later(2));
  expect(next.last).toEqual({ line: "aoto --live undo" });
  expect(sessionReducer(next, { kind: "samples", view: later(1) })).toBe(next);
});

test("a command that ran replaces the view and becomes the last command", () => {
  const next = later(1, { dirty: true });
  expect(sessionReducer(open, { kind: "ran", line: "aoto --live undo", view: next, dropped: 0 })).toEqual({
    ...open,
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
    // 頼んだ依頼への答えなら、行だけは出す (次のテスト)。
    const answered = sessionReducer(open, { kind: "ran", line: "x", view: stale, dropped: 0 });
    expect({ ...answered, last: open.last }).toEqual(open);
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
  const late = later(1, { document: DOC, revision: 50, runtime: runtime({ revision: 9 }) });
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

test("the shortcut list and the close flow are screen state that survives a new view", () => {
  const listed = sessionReducer(INITIAL_SESSION, { kind: "shortcuts", open: true });
  expect(listed.shortcuts).toBe(true);
  expect(sessionReducer(listed, { kind: "shortcuts", open: false }).shortcuts).toBe(false);
  const asking = sessionReducer(listed, {
    kind: "dialog",
    change: { closing: { phase: "confirm", path: null, error: null } },
  });
  expect(asking.closing).toEqual({ phase: "confirm", path: null, error: null });
  expect(asking.shortcuts).toBe(true);
  expect(INITIAL_SESSION.closing).toEqual({ phase: "idle" });
  expect(FILE_ACTIONS).toEqual(["new", "open", "save", "save_as", "close"]);
});

test("a notice of protection older than the newest one taken is dropped", () => {
  const drawn = view({ sequence: "7" });
  const told = (sequence: string, protection: Protection, document = drawn.document) => ({
    kind: "protection" as const,
    change: { document, sequence, protection },
  });
  const full: Protection = { state: "degraded", reason: "no space" };
  const safe: Protection = { state: "protected" };
  const warned = sessionReducer({ ...INITIAL_SESSION, view: drawn }, told("7", full));
  expect(sessionReducer(warned, told("6", safe))).toBe(warned);
  // 桁が違っても、文字列ではなく数で比べる。同じ番号なら、あとから届いたほう。
  expect(sessionReducer(warned, told("10", safe)).told?.protection).toEqual(safe);
  expect(sessionReducer(warned, told("7", safe)).told?.protection).toEqual(safe);
  // 起動し直したアプリの知らせは、番号が小さくても新しい。
  expect(sessionReducer(warned, told("1", safe, "00000000000000ff.0")).told?.protection).toEqual(safe);
});

test("the open chain follows the selected track, and closes with the document", () => {
  const closed = sessionReducer(open, { kind: "selected", at: { track: 11, scene: 1 } });
  expect(closed.chain).toBeNull();
  const chained = sessionReducer(open, { kind: "chain", track: 10 });
  expect(chained.chain).toBe(10);
  expect(sessionReducer(chained, { kind: "selected", at: { track: 11, scene: 1 } }).chain).toBe(11);
  const same = sessionReducer(chained, { kind: "loaded", view: later(1) });
  expect(same.chain).toBe(10);
  const replaced = later(1, { document: NEXT_DOC, revision: 0 });
  expect(sessionReducer(chained, { kind: "loaded", view: replaced }).chain).toBeNull();
  expect(sessionReducer(chained, { kind: "chain", track: null }).chain).toBeNull();
});
