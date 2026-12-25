import { expect, test, vi } from "vitest";
import { clip, track, view } from "../test/fixtures";
import {
  clipClick,
  fileRequestFor,
  fileShortcut,
  INITIAL_SESSION,
  selectionAfter,
  sessionReducer,
  statusText,
  type FilePrompts,
  type SessionState,
} from "./session";

const AT = { track: 1, scene: 1 };
const open: SessionState = { view: view(), last: { line: "aoto --live show" }, selected: AT };

test("a loaded project is shown without touching the last command", () => {
  const loaded = view();
  expect(sessionReducer(INITIAL_SESSION, { kind: "loaded", view: loaded })).toEqual({
    ...INITIAL_SESSION,
    view: loaded,
  });
});

test("a command that ran replaces the view and becomes the last command", () => {
  const next = view({ dirty: true });
  expect(
    sessionReducer(open, { kind: "ran", line: "aoto --live undo", command: { type: "undo" }, view: next }),
  ).toEqual({
    view: next,
    last: { line: "aoto --live undo" },
    selected: AT,
  });
});

test("a failed command keeps the view and records the error", () => {
  const failed = sessionReducer(open, { kind: "failed", line: "aoto --live tempo-set 0", error: "out of range" });
  expect(failed.view).toBe(open.view);
  expect(failed.last).toEqual({ line: "aoto --live tempo-set 0", error: "out of range" });
});

test("external commands are marked and keep the open clip", () => {
  const next = sessionReducer(open, {
    kind: "external",
    view: view(),
    request: { op: "dispatch", command: { type: "undo" } },
  });
  expect(next.last).toEqual({ line: "aoto --live undo", external: true });
  expect(next.selected).toEqual(AT);
});

test("replacing the project closes the open clip, saving does not", () => {
  const replaced = { view: view(), request: { op: "open", path: "/a.aoto" } } as const;
  expect(sessionReducer(open, { kind: "external", ...replaced }).selected).toBeNull();
  expect(sessionReducer(open, { kind: "external", view: view(), request: { op: "new" } }).selected).toBeNull();
  expect(sessionReducer(open, { kind: "file_done", ...replaced }).selected).toBeNull();
  expect(sessionReducer(open, { kind: "file_done", ...replaced }).last).toEqual({ line: "aoto --live open /a.aoto" });

  const saved = { view: view(), request: { op: "save", path: null } } as const;
  expect(sessionReducer(open, { kind: "external", ...saved }).selected).toEqual(AT);
  expect(sessionReducer(open, { kind: "file_done", ...saved }).selected).toEqual(AT);
});

test("selecting a clip opens it", () => {
  expect(sessionReducer(INITIAL_SESSION, { kind: "selected", at: AT }).selected).toEqual(AT);
});

test("status shows the error, or ok with the origin", () => {
  expect(statusText({ line: "x" })).toBe("ok");
  expect(statusText({ line: "x", external: true })).toBe("ok · CLI から");
  expect(statusText({ line: "x", error: "boom" })).toBe("boom");
});

test("clicking a slot launches a clip, stops a playing track, or creates a clip", () => {
  const withClip = track({ clips: [clip(), null] });
  expect(clipClick(withClip, AT, null)).toEqual({
    command: { type: "clip_launch", track: 1, scene: 1 },
    select: true,
  });
  expect(clipClick(withClip, { track: 1, scene: 2 }, 50)).toEqual({
    command: { type: "track_stop", track: 1 },
    select: false,
  });
  expect(clipClick(withClip, { track: 1, scene: 2 }, null)).toEqual({
    command: { type: "clip_set", track: 1, scene: 2, name: "Clip 2" },
    select: true,
  });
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

test("new and open ask before discarding unsaved changes", async () => {
  const dirty = view({ dirty: true });
  const declined = prompts({ discard: false });
  await expect(fileRequestFor("new", dirty, declined)).resolves.toBeNull();
  await expect(fileRequestFor("open", dirty, declined)).resolves.toBeNull();
  expect(declined.pickFileToOpen).not.toHaveBeenCalled();

  await expect(fileRequestFor("new", dirty, prompts())).resolves.toEqual({ op: "new" });

  const clean = prompts({ open: "/a.aoto" });
  await expect(fileRequestFor("open", view(), clean)).resolves.toEqual({ op: "open", path: "/a.aoto" });
  expect(clean.confirmDiscard).not.toHaveBeenCalled();
});

test("open and save stop when the file dialog is cancelled", async () => {
  await expect(fileRequestFor("open", view(), prompts())).resolves.toBeNull();
  await expect(fileRequestFor("save", view(), prompts())).resolves.toBeNull();
});

test("save reuses the current file, save as always asks", async () => {
  const saved = view({ path: "/a.aoto" });
  const untouched = prompts();
  await expect(fileRequestFor("save", saved, untouched)).resolves.toEqual({ op: "save", path: null });
  expect(untouched.pickFileToSave).not.toHaveBeenCalled();

  const asked = prompts({ save: "/b.aoto" });
  await expect(fileRequestFor("save_as", saved, asked)).resolves.toEqual({
    op: "save",
    path: "/b.aoto",
    overwrite: true,
  });
  expect(asked.pickFileToSave).toHaveBeenCalledExactlyOnceWith("/a.aoto");
  await expect(fileRequestFor("save", view(), prompts({ save: "/c.aoto" }))).resolves.toEqual({
    op: "save",
    path: "/c.aoto",
    overwrite: true,
  });
});

test("removing a track closes its clip and moves the selection on later tracks down by one", () => {
  const at = { track: 2, scene: 1 };
  const before = [track({ id: 10 }), track({ id: 11 }), track({ id: 12 })];
  expect(selectionAfter(at, { type: "track_remove", track: 2 }, before)).toBeNull();
  expect(selectionAfter(at, { type: "track_remove", track: 1 }, before)).toEqual({ track: 1, scene: 1 });
  expect(selectionAfter(at, { type: "track_remove", track: 3 }, before)).toEqual(at);
  expect(selectionAfter(at, { type: "track_rename", track: 2, name: "Kick" }, before)).toEqual(at);
  expect(selectionAfter(null, { type: "track_remove", track: 1 }, before)).toBeNull();
});

test("a track removed by its id moves the selection the same way as by its number", () => {
  const at = { track: 2, scene: 1 };
  const before = [track({ id: 10 }), track({ id: 11 }), track({ id: 12 })];
  expect(selectionAfter(at, { type: "track_remove", track: { id: 11 } }, before)).toBeNull();
  expect(selectionAfter(at, { type: "track_remove", track: { id: 10 } }, before)).toEqual({ track: 1, scene: 1 });
  expect(selectionAfter(at, { type: "track_remove", track: { id: 12 } }, before)).toEqual(at);
  // どのトラックが消えたか分からなければ、開いているクリップは閉じる。
  expect(selectionAfter(at, { type: "track_remove", track: { id: 99 } }, before)).toBeNull();
});

test("the selection follows a track removed from the GUI or from the CLI", () => {
  const command = { type: "track_remove", track: 1 } as const;
  const line = "aoto --live track-remove 1";
  expect(sessionReducer(open, { kind: "ran", line, command, view: view() }).selected).toBeNull();
  const later: SessionState = { ...open, selected: { track: 2, scene: 2 } };
  const external = { kind: "external", view: view(), request: { op: "dispatch", command } } as const;
  expect(sessionReducer(later, external).selected).toEqual({ track: 1, scene: 2 });
  // CLI が ID で消しても (aoto --live track-remove id:10)、消える前の並びから番号を求める。
  const byId = {
    kind: "external",
    view: view(),
    request: { op: "dispatch", command: { type: "track_remove", track: { id: 10 } } },
  } as const;
  expect(sessionReducer(later, byId).selected).toEqual({ track: 1, scene: 2 });
  expect(sessionReducer(open, byId).selected).toBeNull();
});
