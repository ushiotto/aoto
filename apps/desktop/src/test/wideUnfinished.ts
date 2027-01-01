// 途中のもの (src/test/unfinishedCases.ts) のうち、右の欄が 2 つ並ぶ窓のもの。
import { fireEvent } from "@testing-library/react";
import { openHearing } from "./hearScene";
import { button } from "./screenSteps";
import type { Unfinished } from "./unfinishedCases";
import { carryOver, source, WIDE_SONG, widen } from "./wideScene";

export const WIDE_CASES: Unfinished[] = [
  {
    what: "a found sound over the open source of a track",
    owner: "hooks/useSlotDrag.ts",
    begin: async () => {
      widen(true);
      fireEvent.click(await button("Kit のデバイスチェーン"));
      fireEvent.click(await button("Kit 1 Source"));
      await openHearing();
      return carryOver(source());
    },
    trace: ".source-place.landing",
    from: WIDE_SONG,
    // 音源のトラックが消えた。
    gone: { ...WIDE_SONG, tracks: WIDE_SONG.tracks.slice(1) },
  },
];
