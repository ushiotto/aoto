import { expect, test } from "vitest";
import { closeDialog } from "./closeDialog";

const choices = (dialog: ReturnType<typeof closeDialog>) => dialog?.buttons.map((button) => button.choice);

test("nothing is shown while no close is under way", () => {
  expect(closeDialog({ phase: "idle" })).toBeNull();
});

test("unsaved changes offer save, discard and cancel; Escape cancels and the focus starts on save", () => {
  const dialog = closeDialog({ phase: "confirm", path: "/music/night drive.aoto", error: null });
  expect(dialog?.title).toBe("保存していない変更があります");
  expect(dialog?.lines).toEqual(["night drive.aoto に、保存していない変更があります。"]);
  expect(dialog?.buttons).toEqual([
    { choice: "save", label: "保存", primary: true },
    { choice: "discard", label: "保存しない", primary: false },
    { choice: "cancel", label: "キャンセル", primary: false },
  ]);
  expect(dialog?.escape).toBe("cancel");
  expect(dialog?.error).toBeNull();
});

test("a project without a file says that saving asks for a place", () => {
  const dialog = closeDialog({ phase: "confirm", path: null, error: "disk full" });
  expect(dialog?.lines).toEqual(["このプロジェクトは、まだファイルに保存していません。"]);
  expect(dialog?.buttons[0]).toEqual({ choice: "save", label: "保存先を選んで保存", primary: true });
  expect(dialog?.error).toBe("disk full");
});

test("waiting shows how many requests are pending and can only be cancelled", () => {
  const dialog = closeDialog({ phase: "waiting", pending: 3 });
  expect(dialog?.lines.join("")).toContain("残り 3 件");
  expect(choices(dialog)).toEqual(["cancel"]);
  expect(dialog?.escape).toBe("cancel");
});

test("what was not sent or refused is counted, and closing anyway is never the default", () => {
  const dialog = closeDialog({ phase: "unfinished", cause: "lost", unsent: 2, refused: 1 });
  expect(dialog?.lines.join("")).toContain("2 件は送っていません。1 件は断られました。");
  expect(dialog?.buttons).toEqual([
    { choice: "cancel", label: "閉じない", primary: true },
    { choice: "proceed", label: "それでも閉じる", primary: false },
  ]);
  expect(dialog?.escape).toBe("cancel");
});

test("a wait that ran out says so and offers to wait again", () => {
  const dialog = closeDialog({ phase: "unfinished", cause: "timeout", pending: 1 });
  expect(dialog?.lines.join("")).toContain("15 秒待ちましたが、1 件の操作が終わっていません。");
  expect(choices(dialog)).toEqual(["wait", "cancel"]);
});

test("while saving or closing there is nothing to choose, and Escape does nothing", () => {
  for (const state of [
    { phase: "working", doing: "saving" },
    { phase: "working", doing: "closing" },
    { phase: "closed" },
  ] as const) {
    const dialog = closeDialog(state);
    expect(dialog?.buttons).toEqual([]);
    expect(dialog?.escape).toBeNull();
  }
  expect(closeDialog({ phase: "working", doing: "saving" })?.title).toBe("保存しています…");
});
