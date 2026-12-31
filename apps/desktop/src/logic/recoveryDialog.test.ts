import { expect, test } from "vitest";
import { recoverable, view } from "../test/fixtures";
import type { RecoveryState } from "./recovery";
import { formatWhen, recoveryDialog, recoveryMark } from "./recoveryDialog";

const SONG = "/music/song.aoto";
const WHEN = new Date(2026, 11, 5, 9, 3).getTime();
const ENTRY = recoverable({ path: SONG, modified_ms: WHEN, edits: { kind: "at_least", count: 7 }, bytes: 1536 });
const BROKEN = recoverable({ journal: "00000000000000b1.2", path: null, problem: "not a journal", bytes: 13 });
const list = (entries = [ENTRY, BROKEN]): RecoveryState => ({
  phase: "list",
  shelf: { entries, bytes: 1549 },
  error: null,
});

const WORK = { journal: ENTRY.journal, entries: 1, dropped_last_entry: false };
const offered = (state: RecoveryState) => recoveryDialog(state)?.buttons.map(({ choice }) => choice);
const text = (state: RecoveryState) => recoveryDialog(state)?.lines.join("\n");
const result = (dropped: boolean) =>
  recoveryDialog({
    phase: "recovered",
    at: { path: null, dirty: true, project: view().project },
    work: { journal: ENTRY.journal, entries: 1, dropped_last_entry: dropped },
  })?.lines;

test("a performance that was being recorded is told between the edits and the torn line", () => {
  const performance = { placed: 2, knobs: 0, knobs_left_out: 0 };
  const work = { ...WORK, dropped_last_entry: true, performance };
  const lines = recoveryDialog({
    phase: "recovered",
    at: { path: null, dirty: true, project: view().project },
    work,
  })?.lines;
  expect(lines).toHaveLength(4);
  expect(lines?.[2]).toContain("演奏を、曲に並べました (2 個)");
});

test("times are readable", () => {
  expect(formatWhen(WHEN)).toBe("2026-12-05 09:03");
});

test("the list says which file, when, how many edits, and the total size", () => {
  const dialog = recoveryDialog(list());
  expect(dialog?.lines).toEqual(["2 件、合計 1.5 KiB。取り戻すか捨てるまで、消えません。"]);
  // 書き留められていないなら、その理由も (片づければ戻ることがある)。
  expect(recoveryDialog(list([ENTRY]), "too much work is left")?.lines[1]).toBe("too much work is left");
  expect(dialog?.rows).toEqual([
    {
      journal: ENTRY.journal,
      name: "song.aoto",
      place: SONG,
      detail: "最後の編集 2026-12-05 09:03 · 編集 7 件以上 · 1.5 KiB",
      problem: null,
      buttons: [
        { choice: "recover", label: "取り戻す", name: "song.aoto の作業を取り戻す" },
        { choice: "discard", label: "捨てる…", name: "song.aoto の作業を捨てる" },
      ],
    },
    {
      journal: BROKEN.journal,
      name: "読めない記録",
      place: BROKEN.journal,
      detail: "13 B",
      problem: "not a journal",
      buttons: [{ choice: "discard", label: "捨てる…", name: "読めない記録 の作業を捨てる" }],
    },
  ]);
  expect(recoveryDialog(list([{ ...ENTRY, current: true }]))?.rows[0]?.detail).toMatch(/^いま開いているファイル · /u);
});

const seen = view({ path: "/music/open.aoto", dirty: true });
test("a choice that loses something is never the default, and Escape always loses nothing", () => {
  const states: RecoveryState[] = [
    list(),
    { phase: "unsaved", entry: ENTRY, seen },
    { phase: "mismatch", entry: ENTRY, seen, unread: null },
    { phase: "force", entry: ENTRY, seen, unread: null },
    { phase: "discard", entry: ENTRY },
    { phase: "recovered", at: { path: SONG, dirty: true, project: view().project }, work: WORK },
  ];
  for (const state of states) {
    const dialog = recoveryDialog(state);
    const primary = dialog?.buttons.filter((button) => button.primary).map(({ choice }) => choice);
    expect(primary).toEqual([dialog?.escape]);
    expect(["later", "back", "done"]).toContain(primary?.[0]);
  }
});

test("each question says what would be lost or what does not match", () => {
  expect(text({ phase: "unsaved", entry: ENTRY, seen })).toContain("保存していない編集は失われます");
  const mismatch = text({ phase: "mismatch", entry: ENTRY, seen, unread: null });
  expect(mismatch).toContain(`${SONG} は、この作業を始めたあとで書き換えられたか、消えています。`);
  // 失う編集があるなら、合わないことを言う段では送らず、失うものは次の段で確かめる。
  expect(offered({ phase: "mismatch", entry: ENTRY, seen, unread: null })).toEqual(["back", "recover_mismatch"]);
  expect(text({ phase: "force", entry: ENTRY, seen, unread: null })).toContain("保存していない編集は失われます");
  const clean = { ...seen, dirty: false };
  expect(offered({ phase: "mismatch", entry: ENTRY, seen: clean, unread: null })).toEqual(["back", "recover_force"]);
  expect(text({ phase: "mismatch", entry: ENTRY, seen: { ...seen, dirty: false }, unread: null })).not.toContain(
    "失われます",
  );
  expect(text({ phase: "discard", entry: ENTRY })).toContain("元に戻せません");
});

test("a file that cannot be looked at names the reason and the way on", () => {
  const silent = { phase: "mismatch", entry: ENTRY, seen, unread: "not_answering" } as const;
  expect(text(silent)).toContain(`${SONG}: ディスクが答えません`);
  expect(text(silent)).toContain("別の場所に保存してください");
  expect(text(silent)).not.toContain("書き換えられた");
  expect(offered(silent)).toEqual(["back", "recover_mismatch"]);
  expect(offered({ ...silent, seen: { ...seen, dirty: false } })).toEqual(["back", "recover_force"]);
  expect(text({ ...silent, phase: "force" })).toContain("保存していない編集は失われます");
  expect(recoveryDialog({ ...silent, phase: "force" })?.title).toContain("ファイルを見ずに");
});

test("the result says when the last edit may be missing", () => {
  expect(result(false)).toEqual([
    "保存していなかったプロジェクト を開いています。まだ保存していません。",
    `記録 ${ENTRY.journal} から、編集 2 件以上を戻しました。`,
  ]);
  const saved = recoveryDialog({
    phase: "recovered",
    at: { path: SONG, dirty: false, project: view().project },
    work: WORK,
  });
  expect(saved?.lines[0]).toBe(`${SONG} を開いています。`);
  expect(result(true)?.[2]).toContain("落ちる直前の編集 1 つ");
});

test("nothing is shown when idle, and nothing can be chosen while the answer is awaited", () => {
  expect(recoveryDialog({ phase: "idle" })).toBeNull();
  for (const doing of ["reading", "recovering", "discarding"] as const) {
    expect(recoveryDialog({ phase: "working", doing })).toMatchObject({ buttons: [], escape: null });
  }
});

test("the status bar marks work that is left", () => {
  expect(recoveryMark(null)).toBeNull();
  expect(recoveryMark(view())).toBeNull();
  expect(recoveryMark(view({ recovery: [ENTRY, BROKEN] }))).toBe("未保存の作業 2 件");
});

test("a journal too large to count says so, and can still be recovered or discarded", () => {
  const row = recoveryDialog(list([{ ...ENTRY, edits: { kind: "unknown" } }]))?.rows[0];
  expect(row?.detail).toBe("最後の編集 2026-12-05 09:03 · 編集の数は不明 (大きいので数えていません) · 1.5 KiB");
  expect(row?.buttons.map(({ choice }) => choice)).toEqual(["recover", "discard"]);
});
