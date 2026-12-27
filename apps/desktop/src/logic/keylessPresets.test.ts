import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { PRESETS } from "./keylessPresets";

test("the operations on the library are complete rows, one for each request", () => {
  expect(registryProblems(PRESETS)).toEqual([]);
  expect(PRESETS.map(({ id, produces }) => [id, produces])).toMatchObject([
    ["presets_open", { ops: ["preset_list"] }],
    ["preset_load", { ops: ["preset_load"] }],
    ["preset_save", { ops: ["preset_save"] }],
    ["preset_rename", { ops: ["preset_rename"] }],
    ["preset_delete", { ops: ["preset_delete"] }],
    ["library_open", { ops: ["preset_list"] }],
    ["library_choose", { ops: ["library_set"] }],
    ["library_reset", { ops: ["library_set"] }],
  ]);
});
