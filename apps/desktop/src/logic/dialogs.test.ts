import { expect, test } from "vitest";
import { isModal, NO_DIALOGS, topDialog, type Dialogs } from "./dialogs";

const closing: Dialogs["closing"] = { phase: "working", doing: "saving" };
const conflict: Dialogs["conflict"] = { phase: "working", doing: "saving" };
const recovery: Dialogs["recovery"] = {
  phase: "list",
  shelf: { entries: [], bytes: 0 },
  error: null,
};

test("one dialog at a time: a conflict met while closing comes before the close itself", () => {
  expect(topDialog(NO_DIALOGS)).toBeNull();
  expect(topDialog({ closing, conflict, recovery })).toBe("conflict");
  expect(topDialog({ ...NO_DIALOGS, closing, recovery })).toBe("closing");
  expect(topDialog({ ...NO_DIALOGS, recovery })).toBe("recovery");
});

test("the screen behind is blocked while any of them, the shortcut list, the audio files or the takes, is up", () => {
  expect(isModal({ ...NO_DIALOGS, shortcuts: false, assetList: false, takeList: false })).toBe(false);
  expect(isModal({ ...NO_DIALOGS, shortcuts: true, assetList: false, takeList: false })).toBe(true);
  expect(isModal({ ...NO_DIALOGS, recovery, shortcuts: false, assetList: false, takeList: false })).toBe(true);
  expect(isModal({ ...NO_DIALOGS, shortcuts: false, assetList: true, takeList: false })).toBe(true);
  expect(isModal({ ...NO_DIALOGS, shortcuts: false, assetList: false, takeList: true })).toBe(true);
});
