import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { KEY_CHANGES } from "./keylessKeys";

test("changing, taking and resetting a key are complete rows, and need no key themselves", () => {
  expect(registryProblems(KEY_CHANGES)).toEqual([]);
  expect(KEY_CHANGES.map(({ id, produces, chords }) => [id, produces, chords])).toMatchObject([
    ["key_change", { ops: ["keys_set"] }, []],
    ["key_take", { ops: ["keys_set", "keys_reset"] }, []],
    ["key_find", { kind: "ui" }, []],
    ["key_reset", { ops: ["keys_reset"] }, []],
  ]);
});
