import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import type { Rack } from "../types";
import { holdsMacro, isMacro, type MacroCommand } from "./premiseMacros";

const [, drive = 0, crush = 0] = track().devices.map(({ id }) => id);
const target = { device: drive, param: "drive_db", from: 0, to: 24 } as const;
const bare = rackOf(70, chainOfRack(71, [drive]));
const full = { ...bare, macros: [macroOf(90, [target])] };
const holds = (command: MacroCommand, ...racks: Rack[]) => holdsMacro(command, project({ tracks: [track({ racks })] }));

const at = { track: { id: 10 }, macro: { id: 90 } };
const ADD: MacroCommand = { type: "macro_add", track: { id: 10 }, rack: { id: 70 }, name: null };
const SET: MacroCommand = { type: "macro_set", ...at, value: 1 };
const aim = { device: { id: drive }, param: "drive_db" } as const;
const UNMAP: MacroCommand = { type: "macro_unmap", ...at, ...aim };
const MAP: MacroCommand = { type: "macro_map", ...at, ...aim, from: null, to: null };

test("a macro is edited only while it is there, and added only to a rack that is there", () => {
  expect([holds(ADD, bare), holds(ADD)]).toEqual([true, false]);
  expect([holds(SET, full), holds(SET, bare), holds(SET)]).toEqual([true, false, false]);
  expect(holds({ ...SET, track: "master" }, full)).toBe(false);
  expect([isMacro(SET), isMacro({ type: "undo" })]).toEqual([true, false]);
});

test("a target is taken away only while the macro has it, and added only from the same rack", () => {
  expect([holds(UNMAP, full), holds(UNMAP, { ...bare, macros: [macroOf(90)] })]).toEqual([true, false]);
  expect(holds({ ...UNMAP, param: "distortion" }, full)).toBe(false);
  expect([holds(MAP, full), holds({ ...MAP, device: { id: crush } }, full)]).toEqual([true, false]);
});
