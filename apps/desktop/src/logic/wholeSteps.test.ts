import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { WHOLE_STEPS } from "./wholeSteps";

test("every edit of the song and of the MIDI map is one step of the history", () => {
  // 曲へ戻す (arrange_return) は再生のコマンドで、段にならない。
  const edits = commandVariants().filter((variant) => variant !== "arrange_return");
  const variants = edits.filter((variant) => /^(arrange|mapping)_/u.test(variant));
  expect(Object.keys(WHOLE_STEPS).toSorted()).toEqual(variants.toSorted());
  expect(new Set(Object.values(WHOLE_STEPS))).toEqual(new Set(["once"]));
});
