import { expect, test } from "vitest";
import { EVERYWHERE } from "./keymapEverywhere";

test("undo and redo repeat while held, and play does not", () => {
  expect(EVERYWHERE.map(({ id, areas, repeat }) => [id, areas, repeat])).toEqual([
    ["undo", ["global"], true],
    ["redo", ["global"], true],
    ["play_stop", ["global"], false],
  ]);
});
