import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { KEYLESS } from "./keyless";

test("no row here has a key: a key belongs in keymap.ts, with the places it works in", () => {
  const keys = KEYLESS.flatMap((row): unknown[] => [...row.chords, ...row.areas]);
  expect(keys, "キーのある操作は src/logic/keymap.ts に書いてください。").toEqual([]);
  expect(registryProblems(KEYLESS)).toEqual([]);
});
