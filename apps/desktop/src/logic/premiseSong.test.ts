import { expect, test } from "vitest";
import { placement } from "../test/songRoll";
import { songProject } from "../test/songTracks";
import type { Project } from "../types";
import type { ScreenCommand } from "./action";
import { holdsSong, isSong } from "./premiseSong";

const SEEN = songProject([placement(1, 0, 4)], [placement(2, 0, 4)], [placement(3, 0, 4)]);
const move = (to: number | null) => {
  const command: ScreenCommand = {
    type: "arrange_move",
    track: { id: 10 },
    placement: { clip: 1 },
    start: 8,
    to_track: to === null ? null : { id: to },
  };
  return command;
};
const holds = (now: Project, to: number | null) => {
  const command = move(to);
  if (!isSong(command)) throw new Error("曲の依頼ではありません");
  return holdsSong(command, { seen: SEEN, now });
};

test("a move is sent only while both songs are as they were seen: nothing is cut that was not shown", () => {
  const cases: [Project, boolean, boolean][] = [
    [SEEN, true, true],
    // ノートだけが変わった。
    [songProject([placement(1, 0, 4, 9)], [placement(2, 0, 4, 9)], []), true, true],
    [songProject([placement(1, 0, 4)], [placement(2, 0, 4), placement(5, 8, 9)], []), true, false],
    [songProject([placement(1, 1, 5)], [placement(2, 0, 4)], []), false, false],
    [songProject([placement(1, 0, 4), placement(5, 8, 9)], [placement(2, 0, 4)], []), false, false],
    [songProject([placement(1, 0, 4)]), true, false],
  ];
  expect(cases.map(([now]) => [holds(now, null), holds(now, 11)])).toEqual(cases.map(([, ...both]) => both));
});
