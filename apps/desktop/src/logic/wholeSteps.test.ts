import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { WHOLE_STEPS } from "./wholeSteps";

test("every edit of the song, of the MIDI map, of several notes, but moving, and of the racks and their macros, but the gain and turning a macro, is one step", () => {
  // 曲へ戻す (arrange_return) は再生のコマンドで、段にならない。
  const variants = commandVariants().filter((variant) =>
    /^(?!notes_move$|arrange_return$|rack_chain_set_gain$|macro_set$)(?:arrange|macro|mapping|notes|placements|rack)_/u.test(
      variant,
    ),
  );
  expect(Object.keys(WHOLE_STEPS).toSorted()).toEqual(variants.toSorted());
  expect(new Set(Object.values(WHOLE_STEPS))).toEqual(new Set(["once"]));
});
