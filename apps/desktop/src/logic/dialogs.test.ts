import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { isModal, NO_DIALOGS, stillOpen, topDialog, type Dialogs } from "./dialogs";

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

test("the screen behind is blocked while any of them, a list, the export or a bounce is up", () => {
  const none = {
    ...NO_DIALOGS,
    shortcuts: false,
    assetList: false,
    takeList: false,
    exportOpen: false,
    bouncing: null,
    placing: null,
  };
  expect(isModal(none)).toBe(false);
  const up = [
    { shortcuts: true },
    { recovery },
    { assetList: true },
    { takeList: true },
    { exportOpen: true },
    { bouncing: 10 },
    { placing: { track: 10, scene: 1 } },
  ];
  expect(up.map((one) => isModal({ ...none, ...one }))).toEqual(up.map(() => true));
});

test("a list and the export stay with their document, and a bounce also with its track", () => {
  const song = project({ tracks: [track({ id: 10 })] });
  const open = { assetList: true, exportOpen: true, bouncing: 10, placing: { track: 10, scene: 1 } };
  expect(stillOpen(open, song, true)).toEqual(open);
  expect(stillOpen({ ...open, bouncing: 11 }, song, true)).toEqual({ ...open, bouncing: null });
  const gone = { track: 10, scene: 99 };
  expect(stillOpen({ ...open, placing: gone }, song, true)).toEqual({ ...open, placing: null });
  expect(stillOpen(open, song, false)).toEqual({
    assetList: false,
    exportOpen: false,
    bouncing: null,
    placing: null,
  });
});
