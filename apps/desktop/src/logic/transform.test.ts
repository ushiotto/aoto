import { expect, test } from "vitest";
import { note } from "../test/fixtures";
import { transformCommand } from "./transform";

const TARGET = { track: 1, clip: 50 };
const at = (id: number, pitch: number, start: number, length: number) => note({ id, pitch, start, length });
const kindsSent = (notes: Parameters<typeof transformCommand>[1]) =>
  (["double", "halve", "reverse", "invert"] as const).filter((how) => transformCommand(TARGET, notes, how) !== null);

test("only a kind that moves a note is sent: a chord is the same backwards, one pitch the same upside down", () => {
  expect(kindsSent([at(1, 60, 0.1, 0.2), at(2, 64, 0.1, 0.2)])).toEqual(["double", "halve", "invert"]);
  expect(kindsSent([at(1, 60, 0.1, 0.2), at(2, 60, 0.7, 0.2)])).toEqual(["double", "halve", "reverse"]);
  expect(kindsSent([at(1, 60, 0, 1), at(2, 64, 0, 0.5)])).toEqual(["double", "halve", "reverse", "invert"]);
});
