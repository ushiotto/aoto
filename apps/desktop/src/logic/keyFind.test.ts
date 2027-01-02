import { expect, test } from "vitest";
import { keyReport } from "../test/keyModel";
import { bound } from "./keyBinding";
import { EVERY_KEY, foundRows, isKeyKind, type KeyFind } from "./keyFind";
import { OPERATIONS } from "./keymap";

const REPORT = keyReport({ track_mute: ["cmd+m"], undo: [] });
const OWN = bound(OPERATIONS, REPORT);
const found = (find: Partial<KeyFind>) => foundRows(OWN, REPORT, { ...EVERY_KEY, ...find }).map(({ id }) => id);

test("nothing typed and nothing chosen shows every row, in order", () => {
  expect(found({})).toEqual(OPERATIONS.map(({ id }) => id));
});

test("words find a row by its name, its key and its line for the CLI, all of them at once", () => {
  expect(found({ words: "ミュート" })).toContain("track_mute");
  expect(found({ words: "⌘m", kind: "changed" })).toEqual(["track_mute"]);
  expect(found({ words: "  TRACK-SET-solo ソロ " })).toEqual(["track_solo"]);
  expect(found({ words: "ミュート 保存" })).toEqual([]);
});

test("rows with a key, rows that can be given one, and changed rows are told apart", () => {
  expect(found({ kind: "changed" })).toEqual(["undo", "track_mute"]);
  const [keyed, free] = [found({ kind: "keyed" }), found({ kind: "free" })];
  expect(keyed).toHaveLength(168);
  expect(free).toHaveLength(60);
  expect(keyed).toContain("track_mute");
  expect(free).toContain("undo");
  expect(free).not.toContain("note_drag");
  expect(found({ kind: "free", words: "ソロ" })).toEqual(["track_solo"]);
});

test("only the names in the list of kinds are kinds", () => {
  expect(isKeyKind("free")).toBe(true);
  expect(isKeyKind("toString")).toBe(false);
});
