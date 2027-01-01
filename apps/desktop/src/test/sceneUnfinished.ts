// シーンの行と、曲の全体の帯の、途中のもの (src/test/unfinishedCases.ts の一部)。
import { fireEvent, screen } from "@testing-library/react";
import { down, move, settled, up } from "./chainHarness";
import { clip, project, track } from "./fixtures";
import { OVERVIEW_CASES } from "./overviewScreen";
import type { Unfinished } from "./unfinishedCases";

const [INTRO, DROP] = [
  { id: 1, name: "Intro" },
  { id: 2, name: "Drop" },
];
const from = project({ scenes: [INTRO, DROP], tracks: [track({ clips: [clip(), null] })] });
/** 1 つめのシーンだけ。 */
const gone = project({ scenes: [INTRO], tracks: [track({ clips: [clip()] })] });
const number = () => screen.getByRole("button", { name: /^シーン 2 Drop/u });
const enter = () => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
};

export const SCENE_CASES: Unfinished[] = [
  ...OVERVIEW_CASES,
  {
    what: "a scene being carried",
    owner: "hooks/useLineDrag.ts",
    begin: () => {
      down(number(), 5, 30);
      move(number(), 5, -10);
      return Promise.resolve(() => {
        up(number(), 5, -10);
      });
    },
    trace: ".scene-row.dragging",
    from,
    gone,
  },
  {
    what: "a new name of a scene",
    owner: "hooks/useHeadMode.ts",
    begin: () => {
      fireEvent.doubleClick(number());
      fireEvent.change(screen.getByRole("textbox", { name: "Drop の新しい名前" }), { target: { value: "Bridge" } });
      return Promise.resolve(enter);
    },
    trace: ".track-name-input",
    from,
    gone,
  },
  {
    what: "the question before removing a scene",
    owner: "hooks/useHeadMode.ts",
    begin: async () => {
      fireEvent.click(screen.getByRole("button", { name: "シーン Drop を消す" }));
      await settled();
      return enter;
    },
    trace: "[role=alertdialog]",
    from,
    gone,
  },
];
