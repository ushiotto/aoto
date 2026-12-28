import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { WHOLE_STEPS } from "./wholeSteps";

test("every edit of the song, the MIDI map, several notes and the racks is one step, but for the gain of a chain", () => {
  const variants = commandVariants().filter((variant) => /^(arrange|mapping|notes|rack)_(?!clear$)/u.test(variant));
  // チェーンの音量は、続けて動かす (src/logic/chainGain.test.ts)。
  expect([...Object.keys(WHOLE_STEPS), "rack_chain_set_gain"].toSorted()).toEqual(variants.toSorted());
  expect(new Set(Object.values(WHOLE_STEPS))).toEqual(new Set(["once"]));
});
