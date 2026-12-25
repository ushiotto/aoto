import { expect, test } from "vitest";
import { isModal, NO_DIALOGS, topDialog, type Dialogs } from "./dialogs";

const closing: Dialogs["closing"] = { phase: "working", doing: "saving" };
const conflict: Dialogs["conflict"] = { phase: "working", doing: "saving" };
const recovery: Dialogs["recovery"] = {
  phase: "list",
  shelf: { entries: [], bytes: 0, unprotected: null },
  error: null,
};

test("one dialog at a time: a conflict met while closing comes before the close itself", () => {
  expect(topDialog(NO_DIALOGS)).toBeNull();
  expect(topDialog({ closing, conflict, recovery })).toBe("conflict");
  expect(topDialog({ ...NO_DIALOGS, closing, recovery })).toBe("closing");
  expect(topDialog({ ...NO_DIALOGS, recovery })).toBe("recovery");
});

test("the screen behind is blocked while any of them, or the shortcut list, is up", () => {
  expect(isModal({ ...NO_DIALOGS, shortcuts: false })).toBe(false);
  expect(isModal({ ...NO_DIALOGS, shortcuts: true })).toBe(true);
  expect(isModal({ ...NO_DIALOGS, recovery, shortcuts: false })).toBe(true);
});
