import { expect, test } from "vitest";
import { registryProblems } from "./keyGuard";
import { RACKS } from "./keylessRacks";

test("the operations on a rack are complete rows, one for each command; opening a chain sends nothing", () => {
  expect(registryProblems(RACKS)).toEqual([]);
  expect(RACKS.map(({ id, produces }) => [id, produces])).toMatchObject([
    ["rack_group", { commands: ["rack_group"] }],
    ["rack_ungroup", { commands: ["rack_ungroup"] }],
    ["rack_remove", { commands: ["rack_remove"] }],
    ["rack_chain_add", { commands: ["rack_chain_add"] }],
    ["rack_chain_remove", { commands: ["rack_chain_remove"] }],
    ["rack_chain_rename", { commands: ["rack_chain_rename"] }],
    ["rack_chain_mute", { commands: ["rack_chain_set_mute"] }],
    ["rack_chain_open", { kind: "ui" }],
  ]);
});
