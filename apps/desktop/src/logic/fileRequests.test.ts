import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import type { View } from "../types";
import type { Laid } from "./performing";
import { FILE_ACTIONS, fileOrder, fileRequestFor, type FilePrompts } from "./fileRequests";

const DOC = "00000000000000a1.0";
const NEXT_DOC = "00000000000000a1.1";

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

test("an operation pressed in one document does nothing to another, not even ask", async () => {
  const pressed = seen({ path: "/a.aoto", dirty: true });
  const other = seen({ path: "/b.aoto", dirty: true, document: NEXT_DOC });
  const lay = vi.fn<(view: View) => Promise<Laid>>((now) => Promise.resolve({ view: now, problem: null }));
  const asked = { ...prompts({ open: "/c.aoto", save: "/c.aoto" }), lay };
  for (const action of ["new", "open", "save", "save_as"] as const)
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ確かめる
    await expect(fileOrder(action, pressed, other, asked)).resolves.toHaveProperty("why");
  for (const prompt of Object.values(asked)) expect(prompt).not.toHaveBeenCalled();
  // 同じ文書なら、そのあとの編集を含めて確かめた状態を前提にする。
  const later = seen({ revision: 9 });
  await expect(fileOrder("new", pressed, later, asked)).resolves.toEqual({
    base: later,
    request: { op: "new", expected_document: DOC, expected_revision: 9 },
  });
});

test("every file operation is listed", () => {
  expect(FILE_ACTIONS).toEqual(["new", "open", "save", "save_as", "close"]);
});

test("a performance is laid before the question of new and open, which is about the document with it; save leaves it alone", async () => {
  const before = seen();
  const after = seen({ revision: 8, dirty: true });
  const lay = vi.fn<(view: View) => Promise<Laid>>().mockResolvedValue({ view: after, problem: null });
  const kept = { ...prompts({ discard: false, open: "/b.aoto", save: "/b.aoto" }), lay };
  await expect(fileOrder("new", before, before, kept)).resolves.toEqual({ request: null, base: after });
  expect(kept.confirmDiscard).toHaveBeenCalledExactlyOnceWith(null);
  const opened = await fileOrder("open", before, before, { ...prompts({ open: "/b.aoto" }), lay });
  expect(opened).toMatchObject({ request: { op: "open", expected_revision: 8 }, base: after });
  lay.mockClear();
  await expect(fileOrder("save", before, before, kept)).resolves.toMatchObject({ base: before });
  expect(lay).not.toHaveBeenCalled();
});

test("a performance that could not be laid is in the question, also when nothing else is unsaved", async () => {
  const lay = vi.fn<(view: View) => Promise<Laid>>().mockResolvedValue({ view: seen(), problem: "full" });
  const asked = { ...prompts({ discard: false }), lay };
  await expect(fileOrder("new", seen(), seen(), asked)).resolves.toMatchObject({ request: null });
  expect(asked.confirmDiscard).toHaveBeenCalledExactlyOnceWith("full");
});
