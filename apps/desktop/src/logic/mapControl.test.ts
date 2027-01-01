import { expect, test } from "vitest";
import { sameKnob, sentBy } from "./mapControl";
import { sourceLabel } from "./mapping";
import { sourceText } from "./mapWords";
import type { MapControl } from "../types";

const ALL: readonly MapControl[] = [
  { cc: 7 },
  { note: 36 },
  { cc14: 7 },
  { cc_twos: 7 },
  { cc_sign: 7 },
  { cc_offset: 7 },
];

const source = (control: MapControl) => ({ input: null, channel: 1, control });
/** 14 ビットの CC 7 と、ふつうの CC 39 が、`other` と同じつまみか。 */
const shared = (other: MapControl) => [{ cc14: 7 }, { cc: 39 }].map((own) => sameKnob(own, other));

test("every way of sending has its words for the CLI and for the list", () => {
  expect(ALL.map((own) => sourceText(source(own)))).toEqual([
    "1/cc/7",
    "1/note/36",
    "1/cc14/7",
    "1/cc-twos/7",
    "1/cc-sign/7",
    "1/cc-offset/7",
  ]);
  expect(ALL.map((own) => sourceLabel(source(own), null))).toEqual([
    "ch1 CC7",
    "ch1 C1",
    "ch1 CC7 14 ビット",
    "ch1 CC7 相対 (2 の補数)",
    "ch1 CC7 相対 (符号と大きさ)",
    "ch1 CC7 相対 (64 からの差)",
  ]);
  expect(ALL.map((own) => sentBy(own).number)).toEqual([7, 36, 7, 7, 7, 7]);
});

test("the two halves of a 14-bit control are one knob, and a note is none of them", () => {
  expect(shared({ cc: 39 })).toEqual([true, true]);
  expect(shared({ cc: 7 })).toEqual([true, false]);
  expect(shared({ cc_sign: 39 })).toEqual([true, true]);
  expect(shared({ note: 39 })).toEqual([false, false]);
  expect(shared({ cc14: 8 })).toEqual([false, false]);
  expect(ALL.map((own) => sameKnob(own, { cc_twos: 7 }))).toEqual([true, false, true, true, true, true]);
});
