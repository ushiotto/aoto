import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import type { ConflictState, Situation } from "./conflict";
import { conflictDialog } from "./conflictDialog";

const SONG = "/music/song.aoto";
const at: Situation = {
  seen: view({ path: SONG, dirty: true }),
  path: SONG,
  found: { bytes: 2048, sha256: "0123456789abcdef".repeat(4) },
  own: true,
  again: false,
  renewed: false,
};
const choosing = (change: Partial<Situation> = {}, error: string | null = null) =>
  conflictDialog({ phase: "choose", at: { ...at, ...change }, error });
const choices = (state: ConflictState) => conflictDialog(state)?.buttons.map(({ choice }) => choice);
const offered = (change: Partial<Situation>) => choices({ phase: "choose", at: { ...at, ...change }, error: null });
/** 「置き換える」のボタンの文。 */
const label = (change: Partial<Situation>) =>
  choosing(change)?.buttons.find(({ choice }) => choice === "overwrite")?.label;

test("nothing is shown while there is no conflict", () => {
  expect(conflictDialog({ phase: "idle" })).toBeNull();
});

test("the question names the file and the version that would be replaced", () => {
  const dialog = choosing({}, "locked");
  expect(dialog?.title).toBe("ファイルが、ほかで書き換えられています");
  expect(dialog?.lines.slice(0, 2)).toEqual([SONG, "ディスクにある版: 2.0 KiB (sha256 0123456789ab…)"]);
  expect(dialog?.error).toBe("locked");
  expect(choosing({ own: false })?.title).toBe("保存先に、もうファイルがあります");
  expect(choosing({ again: true })?.title).toBe("確かめているあいだに、ファイルがまた変わりました");
  expect(choosing({ found: null })?.title).toBe("開いていたファイルがありません");
});

test("only what makes sense is offered: no reopening of another file, no overwriting of a missing one", () => {
  expect(offered({})).toEqual(["elsewhere", "reopen", "overwrite", "cancel"]);
  expect(offered({ own: false })).toEqual(["elsewhere", "overwrite", "cancel"]);
  expect(offered({ found: null })).toEqual(["elsewhere", "cancel"]);
});

test("a choice that loses something is never the default, and Escape always loses nothing", () => {
  const states: ConflictState[] = [
    { phase: "choose", at, error: null },
    { phase: "choose", at: { ...at, own: false }, error: null },
    { phase: "choose", at: { ...at, found: null }, error: null },
    { phase: "reopen", at, fresh: at.seen },
    { phase: "replace", at },
  ];
  for (const state of states) {
    const dialog = conflictDialog(state);
    const primary = dialog?.buttons.filter((button) => button.primary).map(({ choice }) => choice);
    expect(primary).toHaveLength(1);
    expect(["elsewhere", "cancel"]).toContain(primary?.[0]);
    expect(dialog?.escape).toBe("cancel");
  }
});

test("reopening says that the unsaved edits are lost", () => {
  const dialog = conflictDialog({ phase: "reopen", at, fresh: at.seen });
  expect(dialog?.lines.join("")).toContain("保存していない編集は失われます");
  expect(dialog?.buttons.map(({ choice }) => choice)).toEqual(["cancel", "reopen_discard"]);
});

test("after an answer was refused, overwriting only leads to a question about the version on disk now", () => {
  expect([label({}), label({ renewed: true })]).toEqual(["この版を置き換える", "この版を置き換える…"]);
  const dialog = conflictDialog({ phase: "replace", at });
  expect(dialog?.lines).toEqual([
    SONG,
    "ディスクにある版: 2.0 KiB (sha256 0123456789ab…)",
    "この版は失われます。元には戻せません。",
  ]);
  // 失うほうは、直前に押したボタンの場所 (右寄り) から離して、左の端に置く。
  expect(dialog?.buttons[0]).toMatchObject({ choice: "overwrite_renewed", apart: true });
  expect(dialog?.buttons.map(({ choice }) => choice)).toEqual(["overwrite_renewed", "cancel"]);
});

test("nothing can be chosen while the answer is awaited", () => {
  for (const doing of ["overwriting", "saving", "reopening"] as const) {
    expect(conflictDialog({ phase: "working", doing })).toMatchObject({ buttons: [], escape: null });
  }
});
