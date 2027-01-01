// 回したマクロが、どの線になったかの文。
import { expect, test } from "vitest";
import { project } from "../test/fixtures";
import type { MacroWritten } from "../types";
import { besideNotes, macroWrittenText } from "./macrosWritten";

const param = (name: "cutoff_hz" | "drive_db" | "resonance" | "gain_db") =>
  ({ type: "device_param", device: 12, param: name }) as const;
const CUTOFF = param("cutoff_hz");
const written = (line: boolean, beside: MacroWritten["beside"]): MacroWritten => ({
  track: 10,
  macro: 14,
  line,
  beside,
});

const text = (line: boolean, ...beside: MacroWritten["beside"]) => macroWrittenText(project({}), written(line, beside));

test("a macro says which targets got a line of their own, and how many", () => {
  expect(text(true)).toBe("マクロ「マクロ」の動きは、マクロの線 1 本に書きました");
  expect(text(true, CUTOFF)).toMatch(/マクロの線 1 本と、「Filter Cutoff」の自分の線 1 本に/u);
  expect(text(false, CUTOFF)).toMatch(/自分の線 1 本に.*マクロの線は書いていません/u);
  const many = [CUTOFF, param("drive_db"), param("resonance"), param("gain_db"), CUTOFF];
  expect(text(true, ...many)).toMatch(/、ほか 1 つの自分の線 5 本/u);
});

test("a macro that is one line alone needs no note", () => {
  expect(besideNotes(project({}))).toEqual([]);
  expect(besideNotes(project({}), [written(true, []), written(true, [CUTOFF])])).toHaveLength(1);
});
