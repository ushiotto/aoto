import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { RACKS } from "./keylessRacks";

test("the operations on a rack are complete rows, one for each command; opening a chain or a macro sends nothing", () => {
  expect(registryProblems(RACKS)).toEqual([]);
  expect(RACKS.map(({ id, produces }) => [id, produces])).toMatchObject([
    ["rack_group", { commands: ["rack_group"] }],
    ["rack_ungroup", { commands: ["rack_ungroup"] }],
    ["rack_move", { commands: ["rack_move"] }],
    ["rack_bypass", { commands: ["rack_set_bypass"] }],
    ["rack_remove", { commands: ["rack_remove"] }],
    ["rack_chain_add", { commands: ["rack_chain_add"] }],
    ["rack_chain_duplicate", { commands: ["rack_chain_duplicate"] }],
    ["rack_chain_remove", { commands: ["rack_chain_remove"] }],
    ["rack_chain_rename", { commands: ["rack_chain_rename"] }],
    ["rack_chain_mute", { commands: ["rack_chain_set_mute"] }],
    ["rack_chain_open", { kind: "ui" }],
    ["macro_add", { commands: ["macro_add"] }],
    ["macro_remove", { commands: ["macro_remove"] }],
    ["macro_rename", { commands: ["macro_rename"] }],
    ["macro_map", { commands: ["macro_map"] }],
    ["macro_range", { commands: ["macro_map"] }],
    ["macro_map_end", { kind: "ui" }],
    ["macro_unmap", { commands: ["macro_unmap"] }],
    ["macro_open", { kind: "ui" }],
  ]);
});
