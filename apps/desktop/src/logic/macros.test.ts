import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { chainOfRack, macroOf, rackOf } from "../test/rackFixtures";
import {
  addMacro,
  addMacroRefusal,
  lossText,
  macroAdded,
  macroViews,
  removeMacro,
  renameMacro,
  setMacro,
  targetRows,
  unmapMacro,
} from "./macros";

const host = track();
const [, drive = 0, , filter = 0] = host.devices.map(({ id }) => id);
const DRIVE = { device: drive, param: "drive_db", from: 0, to: 24 } as const;
const CUTOFF = { device: filter, param: "cutoff_hz", from: 8000, to: 200 } as const;
const PUSH = macroOf(90, [DRIVE, CUTOFF], { name: "Push" });
const PLAIN = macroOf(91);
const RACK = { ...rackOf(70, chainOfRack(71, [drive, filter])), macros: [PUSH, PLAIN] };

test("every edit names the macro by its id, on a track and on the master", () => {
  const at = { track: { id: host.id }, macro: { id: 90 } };
  expect(addMacro(host, RACK)).toEqual({ type: "macro_add", track: { id: host.id }, rack: { id: 70 }, name: null });
  expect(removeMacro(host, PUSH)).toEqual({ type: "macro_remove", ...at });
  expect(setMacro(host, PUSH, 0.5)).toEqual({ type: "macro_set", ...at, value: 0.5 });
  expect(unmapMacro(host, PUSH, DRIVE)).toEqual({
    type: "macro_unmap",
    ...at,
    device: { id: drive },
    param: "drive_db",
  });
  expect(removeMacro({ id: "master" }, PUSH)).toMatchObject({ track: "master" });
});

test("a name is trimmed, may be taken away, and is not sent when it stays the same", () => {
  expect(renameMacro(host, PUSH, "  Pull ")).toMatchObject({ type: "macro_rename", name: "Pull" });
  expect(renameMacro(host, PUSH, " ")).toMatchObject({ name: "" });
  expect(renameMacro(host, PUSH, "Push ")).toBeNull();
});

test("the ninth macro is refused with the reason; an added one is found by what was not there before", () => {
  const full = { ...RACK, macros: Array.from({ length: 8 }, (_, index) => macroOf(100 + index)) };
  expect(addMacroRefusal(RACK)).toBeNull();
  expect(addMacroRefusal(full)).toMatch(/8 個/u);
  expect(macroAdded(RACK, { ...RACK, macros: [PUSH, PLAIN, macroOf(92)] })).toBe(92);
  expect(macroAdded(rackOf(70), RACK)).toBe(90);
  expect(macroAdded(RACK, RACK)).toBeNull();
  expect(macroAdded(RACK)).toBeNull();
});

test("a macro is called by its name, or by its number; its targets say the device, the parameter and the range", () => {
  expect(macroViews(host, 2, RACK).map(({ caption, label }) => [caption, label])).toEqual([
    ["Push", `${host.name} ラック 2 マクロ 1 Push`],
    ["M2", `${host.name} ラック 2 マクロ 2`],
  ]);
  expect(macroViews(host, 1, rackOf(70))).toEqual([]);
  expect(targetRows(host, PUSH).map(({ name, range }) => [name, range])).toEqual([
    ["2 Drive Drive", "0 dB – 24 dB"],
    ["4 Filter Cutoff", "8000 Hz – 200 Hz"],
  ]);
});

test("what a macro of this rack lost is told by name, without the number of a device that is gone", () => {
  const lost = { track: { id: host.id }, rack: 70, macro: 90, device: filter, param: "cutoff_hz" } as const;
  const at = { ...lost, track: host.id };
  expect(lossText([at], RACK)).toBe("Push: Filter Cutoff が外れた。⌘Z で戻る");
  const more = [at, { ...at, macro: 91, param: "drive_db" }, { ...at, param: "resonance" }] as const;
  expect(lossText(more, RACK)).toBe("Push: Filter Cutoff、Filter Resonance。M2: Drive Drive が外れた。⌘Z で戻る");
  expect(lossText([{ ...at, macro: 99 }], RACK)).toBe("");
  expect(lossText([], RACK)).toBe("");
});
