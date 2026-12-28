import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { WHOLE_STEPS } from "./wholeSteps";

test("every edit of the song, of the MIDI map, of several notes, but moving, and of the racks is one step of the history", () => {
  // 曲へ戻す (arrange_return) は再生のコマンドで、段にならない。
  const variants = commandVariants().filter((variant) =>
    /^(?!notes_(?:clear|move)$|arrange_return$)(?:arrange|mapping|notes|rack)_/u.test(variant),
  );
  expect(Object.keys(WHOLE_STEPS).toSorted()).toEqual(variants.toSorted());
  expect(new Set(Object.values(WHOLE_STEPS))).toEqual(new Set(["once"]));
});
