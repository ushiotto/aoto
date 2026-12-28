import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { WHOLE_STEPS } from "./wholeSteps";

test("every edit of the song, of the MIDI map and of the racks is one step of the history", () => {
  const variants = commandVariants().filter((variant) => /^(arrange|mapping|rack)_/u.test(variant));
  expect(Object.keys(WHOLE_STEPS).toSorted()).toEqual(variants.toSorted());
  expect(new Set(Object.values(WHOLE_STEPS))).toEqual(new Set(["once"]));
});
