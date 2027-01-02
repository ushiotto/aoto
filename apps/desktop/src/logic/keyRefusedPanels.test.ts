import { expect, test } from "vitest";
import { PANELS } from "./keyRefusedPanels";

test("an answer in a dialog is never given a key", () => {
  const ids = PANELS.flatMap(({ operations }): readonly string[] => operations);
  expect(ids).toEqual(expect.arrayContaining(["take_discard", "export_start", "pads_clear"]));
});
