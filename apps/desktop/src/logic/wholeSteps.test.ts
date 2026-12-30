import { expect, test } from "vitest";
import { commandVariants } from "../test/sources";
import { WHOLE_STEPS } from "./wholeSteps";

test("every edit of the song and of several notes, but moving, pulling an edge and how strong they are, of the MIDI map, of the pads, of the scenes, moving and copying a track, and of the racks and their macros, but the gain and turning a macro, is one step", () => {
  // 曲へ戻す (arrange_return) のとシーンの起動は、再生のコマンドで、段にならない。
  const variants = commandVariants().filter((variant) =>
    /^(?!notes_(?:move|velocity)$|placements_move$|arrange_(?:move|trim|return)$|rack_chain_set_gain$|macro_set$|scene_launch$)(?:arrange|macro|mapping|notes|pads?|placements|rack|scene)_|^track_(?:duplicate|move)$/u.test(
      variant,
    ),
  );
  expect(Object.keys(WHOLE_STEPS).toSorted()).toEqual(variants.toSorted());
  expect(new Set(Object.values(WHOLE_STEPS))).toEqual(new Set(["once"]));
});
