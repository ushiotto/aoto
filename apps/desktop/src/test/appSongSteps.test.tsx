// 曲の配置を、キーで続けて直したときの、Undo の段: 選び直すまでは 1 つの合言葉。何かを切るものと写しは、それだけで 1 段。
import { expect, test, vi } from "vitest";
import type { PlacementSummary } from "../types";
import { answering, requests } from "./appHarness";
import { down, settled, up } from "./chainHarness";
import { FIRST, focusSong, inRow, lane, openSong, SECOND, sent } from "./songEditor";
import { placement } from "./songRoll";
import { songProject } from "./songTracks";
import { gesturesOf } from "./stepApp";

vi.mock(import("../api"));

const click = (row: 1 | 2, x: number, more: object = {}) => {
  const on = lane(`T${row}`);
  down(on, x, inRow(row), more);
  up(on, x, inRow(row), more);
  focusSong();
};
const gestures = () => gesturesOf(requests().filter(({ op }) => op === "dispatch"));
const NEXT = "{Alt>}{ArrowRight}{/Alt}";
const BACK = "{Alt>}{ArrowLeft}{/Alt}";
const LONGER = "{Alt>}{Shift>}{ArrowRight}{/Shift}{/Alt}";

async function song() {
  const user = await openSong();
  return async (keys: string) => {
    await user.keyboard(keys);
    await settled();
  };
}
/** 依頼のたびに、行 1 が順にこうなる。 */
function becoming(...rows: PlacementSummary[][]) {
  answering(() => ({ project: songProject(rows.shift() ?? FIRST, SECOND) }));
}
const [one, , three] = FIRST;
const at = (start: number, end: number) => [one, placement(2, start, end), three].filter((own) => own !== undefined);

test("moves of the chosen placement are one step until its edge is pulled or it is chosen again", async () => {
  const press = await song();
  click(1, 300);
  becoming(at(12, 16), at(16, 20), at(16, 24), at(12, 20), at(8, 16));
  await press(NEXT + NEXT);
  await press(LONGER);
  await press(BACK);
  click(1, 100);
  click(1, 350);
  await press(BACK);
  expect(sent().map(({ type }) => type)).toEqual([
    "arrange_move",
    "arrange_move",
    "arrange_trim",
    "arrange_move",
    "arrange_move",
  ]);
  const [first, second, pulled, after, again] = gestures();
  expect(first).toMatch(/^0a1:place:2:/u);
  expect(second).toBe(first);
  expect(pulled).toMatch(/^0a1:span:2:/u);
  expect(new Set([first, pulled, after, again]).size).toBe(4);
});

test("several chosen ones move as one step until the choice changes", async () => {
  const press = await song();
  click(1, 700);
  click(2, 100, { shiftKey: true });
  await press(NEXT + NEXT);
  click(1, 700);
  click(2, 100, { shiftKey: true });
  await press(NEXT);
  const [first, second, again] = gestures();
  expect(sent().map(({ type }) => type)).toEqual(["placements_move", "placements_move", "placements_move"]);
  expect(first).toMatch(/^0a1:placements:/u);
  expect(second).toBe(first);
  expect(again).not.toBe(first);
});

test("a move that cuts, and a copy, are a step of their own", async () => {
  const press = await song();
  click(1, 300);
  await press(BACK);
  await press(BACK);
  await press("{Escape}");
  click(1, 700);
  await press("{Meta>}d{/Meta}");
  expect(sent().map(({ type }) => type)).toEqual(["arrange_move", "arrange_duplicate"]);
  expect(gestures()).toEqual([undefined, undefined]);
});

test("several that cut something are a step of their own too", async () => {
  const press = await song();
  click(1, 100);
  click(2, 100, { shiftKey: true });
  await press(NEXT);
  await press(NEXT);
  expect(sent().map(({ type }) => type)).toEqual(["placements_move"]);
  expect(gestures()).toEqual([undefined]);
});
