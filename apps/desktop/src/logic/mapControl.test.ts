import { expect, test } from "vitest";
import { sameKnob, sentBy, setWay, wayOf } from "./mapControl";
import { sourceLabel } from "./mapping";
import { sourceText } from "./mapWords";
import { project } from "../test/fixtures";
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
    "ch1 CC7",
    "ch1 CC7",
    "ch1 CC7",
    "ch1 CC7",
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

/** CC 7 (入力 101、チャンネル 2) が `control` の送り方でパンを動かすプロジェクト。 */
const mapped = (control: MapControl) =>
  project({
    mappings: [
      {
        id: 90,
        source: { input: "101", channel: 2, control },
        target: { type: "track_mix", track: 10, param: "pan" },
        range: { from: -1, to: 1 },
      },
    ],
  });

test("only the way changes: the input, the channel and the number stay", () => {
  const ways = ["cc", "cc14", "cc-twos", "cc-sign", "cc-offset"];
  const controls = [{ cc: 7 }, { cc14: 7 }, { cc_twos: 7 }, { cc_sign: 7 }, { cc_offset: 7 }];
  expect(wayOf({ cc14: 7 })?.choices.map(([way]) => way)).toEqual(ways);
  expect(ways.map((way) => setWay(90, way)(mapped({ cc: 7 })))).toEqual([
    null,
    ...controls.slice(1).map((control) => ({
      type: "mapping_set_source",
      mapping: { id: 90 },
      source: { input: "101", channel: 2, control },
    })),
  ]);
  expect(controls.map((control) => wayOf(control)?.way)).toEqual(ways);
  expect(setWay(90, "cc")(mapped({ cc_sign: 7 }))).toMatchObject({ source: { control: { cc: 7 } } });
});

test("a note has no way, a high number has no 14 bits, and what is gone is not changed", () => {
  expect(wayOf({ note: 7 })).toBeNull();
  expect([31, 32].map((cc) => wayOf({ cc })?.choices.length)).toEqual([5, 4]);
  expect(setWay(90, "cc14")(mapped({ cc: 32 }))).toBeNull();
  expect(setWay(90, "cc14")(mapped({ note: 7 }))).toBeNull();
  expect(setWay(91, "cc14")(mapped({ cc: 7 }))).toBeNull();
});
