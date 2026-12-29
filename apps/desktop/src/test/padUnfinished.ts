// 途中のもの (src/test/unfinishedCases.ts) のうち、ドラムのパッドのもの。選んだマスは、トラックに付いている。
import { fireEvent, screen } from "@testing-library/react";
import { project, track } from "./fixtures";
import { drumTrack, padOn } from "./padFixture";
import { press } from "./screenSteps";
import type { Unfinished } from "./unfinishedCases";

// はじめに選ばれているマス (C1) は空: 戻ったあとの Delete が何か送れば、選んだマスを覚えていたということ。
const KIT = [padOn(20, 40, null, { name: "Kick" }), padOn(21, 38, null, { name: "Snare" })];
const FROM = project({ tracks: [drumTrack(KIT), track({ id: 11, name: "Bass" })] });

export const PAD_CASES: Unfinished[] = [
  {
    what: "the chosen pad",
    owner: "hooks/usePads.ts",
    begin: async () => {
      await press("Drums のデバイスチェーン");
      fireEvent.click(screen.getByRole("option", { name: /^D1 Snare/u }));
      return () => {
        // マス目があれば、選んだパッドを消す。
        const grid = document.querySelector(".pad-grid");
        if (grid !== null) fireEvent.keyDown(grid, { key: "Delete" });
      };
    },
    trace: '.pad-cell[aria-selected="true"][aria-label^="D1"]',
    from: FROM,
    gone: project({ tracks: [track({ id: 11, name: "Bass" })] }),
  },
];
