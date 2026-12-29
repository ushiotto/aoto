import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { believedOf, commandsRequest, expecting, SHOW, undoPerformance } from "./request";

const SEEN = { document: "00000000000000a1.3", revision: 12 };

test("what the screen believes is the document and revision of the view it shows", () => {
  expect(believedOf(view({ document: "00000000000000a1.3", revision: 12, sequence: "40" }))).toEqual(SEEN);
});

test("every dispatch carries both expectations, and the gesture key only when there is one", () => {
  expect(commandsRequest([{ type: "undo" }], SEEN)).toEqual({
    op: "dispatch",
    command: { type: "undo" },
    expected_document: "00000000000000a1.3",
    expected_revision: 12,
  });
  expect(commandsRequest([{ type: "tempo_set", bpm: 121 }], SEEN, "tempo:12")).toEqual({
    op: "dispatch",
    command: { type: "tempo_set", bpm: 121 },
    expected_document: "00000000000000a1.3",
    expected_revision: 12,
    gesture: "tempo:12",
  });
  expect(Object.keys(commandsRequest([{ type: "undo" }], SEEN))).not.toContain("gesture");
});

test("one operation is one command, or one batch that passes or fails as a whole", () => {
  const faster = { type: "tempo_set", bpm: 121 } as const;
  expect(commandsRequest([faster], SEEN, "g")).toEqual({
    op: "dispatch",
    command: faster,
    ...expecting(SEEN),
    gesture: "g",
  });
  expect(commandsRequest([faster, faster], SEEN, "g")).toEqual({
    op: "batch",
    commands: [faster, faster],
    ...expecting(SEEN),
    gesture: "g",
  });
});

test("expectations name the document and the revision together", () => {
  expect(expecting(SEEN)).toEqual({ expected_document: "00000000000000a1.3", expected_revision: 12 });
});

test("reading expects nothing", () => {
  expect(SHOW).toEqual({ op: "show" });
});

test("undoing a performance expects the revision it ended at, not the newest one", () => {
  expect(undoPerformance({ document: "00000000000000a1.0", revision: 5 })).toEqual({
    op: "dispatch",
    command: { type: "undo" },
    expected_document: "00000000000000a1.0",
    expected_revision: 5,
  });
});
