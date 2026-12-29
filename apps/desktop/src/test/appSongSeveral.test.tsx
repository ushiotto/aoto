// 曲で配置をいくつも選んで、まとめて動かす・写す・消すこと。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, holdNextAnswer } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { boxes, chosen, FIRST, focusSong, inRow, lane, live, names, openSong, SECOND, sent } from "./songEditor";
import { placement } from "./songRoll";
import { songProject } from "./songTracks";

vi.mock(import("../api"));

const SHIFT = { shiftKey: true };
const click = (row: 1 | 2, x: number, more: object = {}) => {
  const on = lane(`T${row}`);
  down(on, x, inRow(row), more);
  up(on, x, inRow(row), more);
};
const count = () => document.querySelector(".song-count")?.textContent;
/** C1 と C4 (トラック 2) を選ぶ。C4 が開いている。 */
async function two() {
  const user = await openSong();
  click(1, 100);
  click(2, 100, SHIFT);
  return user;
}
const TWO = [{ clip: 1 }, { clip: 4 }];

test("Shift or Command and a click add and take away, a plain click chooses one, and nothing is sent", async () => {
  await two();
  expect([chosen(), count()]).toEqual([
    [
      ["T1", ["0px", "200px"]],
      ["T2", ["0px", "400px"]],
    ],
    "2 個を選択",
  ]);
  click(1, 700, { metaKey: true });
  expect(count()).toBe("3 個を選択");
  click(1, 100, SHIFT);
  expect(chosen()).toEqual([
    ["T1", ["600px", "200px"]],
    ["T2", ["0px", "400px"]],
  ]);
  click(1, 300);
  expect([chosen(), count()]).toEqual([[["T1", ["200px", "200px"]]], undefined]);
  expect(sent()).toEqual([]);
});

test("a frame from empty ground shows what it takes, and chooses it on release; a click there goes back to one", async () => {
  await openSong();
  down(lane("T1"), 500, inRow(1));
  move(lane("T1"), 390, inRow(2));
  expect([boxes(".note-frame").length, chosen(), count()]).toEqual([
    1,
    [
      ["T1", ["200px", "200px"]],
      ["T2", ["0px", "400px"]],
    ],
    "2 個を選択",
  ]);
  up(lane("T1"), 390, inRow(2));
  expect([boxes(".note-frame").length, count()]).toEqual([0, "2 個を選択"]);
  click(1, 500);
  expect(chosen()).toEqual([["T1", ["200px", "200px"]]]);
  click(1, 500);
  expect(chosen()).toEqual([["T1", ["200px", "200px"]]]);
  expect(sent()).toEqual([]);
});

test("Command+A chooses all, Escape gives all up", async () => {
  const user = await openSong();
  focusSong();
  await user.keyboard("{Meta>}a{/Meta}");
  expect(count()).toBe("4 個を選択");
  await user.keyboard("{Escape}");
  expect([chosen(), count()]).toEqual([[], undefined]);
});

test("one of them carries all: every landing and cut is shown, one command is sent, and they are drawn there", async () => {
  await two();
  const answer = holdNextAnswer();
  down(lane("T1"), 100, inRow(1));
  move(lane("T1"), 200, inRow(1));
  expect([boxes(".song-landing"), boxes(".song-lost"), live()]).toEqual([
    [
      ["100px", "200px"],
      ["100px", "400px"],
    ],
    [["200px", "100px"]],
    "2 個を動かす・1 つを切る",
  ]);
  up(lane("T1"), 200, inRow(1));
  await settled();
  expect(sent()).toEqual([{ type: "placements_move", placements: TWO, beats: 4, tracks: 0 }]);
  expect([names("T1").slice(0, 2), names("T2")]).toEqual([
    [
      ["C1", "100px"],
      ["C2", "300px"],
    ],
    [["C4", "100px"]],
  ]);
  await act(async () => {
    answer();
    await settled();
  });
});

test("with Option it is copied, also when the key goes down while the pointer rests, and the copies are chosen", async () => {
  const user = await two();
  down(lane("T1"), 100, inRow(1));
  move(lane("T1"), 500, inRow(1));
  expect(live()).toBe("2 個を動かす");
  await user.keyboard("{Alt>}");
  expect([live(), boxes(".song-lifted")]).toEqual(["2 個を写す", []]);
  answering({
    project: songProject(
      [...FIRST.slice(0, 2), placement(8, 16, 24), ...FIRST.slice(2)],
      [...SECOND, placement(9, 16, 32)],
    ),
  });
  up(lane("T1"), 500, inRow(1), { altKey: true });
  await settled();
  expect(sent()).toEqual([{ type: "placements_copy", placements: TWO, beats: 16, tracks: 0 }]);
  expect(chosen()).toEqual([
    ["T1", ["400px", "200px"]],
    ["T2", ["400px", "400px"]],
  ]);
});

test("the keys move all by one line and copy all behind; what cuts is shown first and sent on the second press", async () => {
  const user = await two();
  focusSong();
  await user.keyboard("{Alt>}{ArrowRight}{/Alt}");
  expect([sent(), live()]).toEqual([[], "2 個を動かす・1 つを切る・もう 1 度押すと決まる"]);
  await user.keyboard("{Alt>}{ArrowRight}{/Alt}");
  await settled();
  expect(sent()).toEqual([{ type: "placements_move", placements: TWO, beats: 4, tracks: 0 }]);
  // 頭から 16 拍まで: 写しは 16 拍うしろで、何も切らない。
  await user.keyboard("{Meta>}d{/Meta}");
  await settled();
  expect(sent().slice(1)).toEqual([{ type: "placements_copy", placements: TWO, beats: 16, tracks: 0 }]);
});

test("a copy again, before the answer, goes behind the copies", async () => {
  const user = await two();
  focusSong();
  const answer = holdNextAnswer();
  const copies = [placement(8, 16, 24), placement(10, 32, 40)];
  const below = [placement(9, 16, 32), placement(11, 32, 48)];
  let made = 0;
  answering(() => {
    made += 1;
    return {
      project: songProject([...FIRST.slice(0, 2), ...copies.slice(0, made)], [...SECOND, ...below.slice(0, made)]),
    };
  });
  await user.keyboard("{Meta>}d{/Meta}{Meta>}d{/Meta}");
  await act(async () => {
    answer();
    await settled();
  });
  expect(sent()).toEqual([
    { type: "placements_copy", placements: TWO, beats: 16, tracks: 0 },
    { type: "placements_copy", placements: [{ clip: 8 }, { clip: 9 }], beats: 16, tracks: 0 },
  ]);
  await user.keyboard("{Delete}");
  await settled();
  expect(sent().at(-1)).toEqual({ type: "placements_remove", placements: [{ clip: 10 }, { clip: 11 }] });
});

test("Delete removes all and chooses nothing; refused, all are chosen again", async () => {
  const user = await two();
  focusSong();
  answering({ kind: "rejected", message: "no" });
  await user.keyboard("{Delete}");
  await settled();
  expect(sent()).toEqual([{ type: "placements_remove", placements: TWO }]);
  expect(count()).toBe("2 個を選択");
  answering({});
  await user.keyboard("{Delete}");
  await settled();
  expect(chosen()).toEqual([]);
});

test("an edge or a split is for one: with several chosen nothing is sent, and the reason is said", async () => {
  const user = await two();
  focusSong();
  await user.keyboard("{Alt>}{Shift>}{ArrowRight}{/Shift}{/Alt}{Meta>}e{/Meta}");
  await settled();
  expect(sent()).toEqual([]);
  expect(screen.getByText(/配置を 1 つだけ選んでください/u)).toBeDefined();
});

test("the answer to a copy does not take away what was chosen in the meantime", async () => {
  const user = await two();
  focusSong();
  const answer = holdNextAnswer();
  answering({ project: songProject([...FIRST.slice(0, 2), placement(8, 16, 24)], [...SECOND, placement(9, 16, 32)]) });
  await user.keyboard("{Meta>}d{/Meta}");
  click(1, 300);
  await act(async () => {
    answer();
    await settled();
  });
  expect(names("T2")).toHaveLength(2);
  expect(chosen()).toEqual([["T1", ["200px", "200px"]]]);
});
