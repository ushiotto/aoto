// 曲に置いたものを、掴んで動かすこと: 離す前に見えるもの、離して送るもの、送らない終わり方。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, external, holdNextAnswer } from "./appHarness";
import { down, move, POINTER, settled, up } from "./chainHarness";
import { boxes, chosen, FIRST, inRow, lane, live, names, openSong, ROW, SECOND, sent, showRows } from "./songEditor";
import { placement } from "./songRoll";
import { songProject } from "./songTracks";

vi.mock(import("../api"));

const SENT = { type: "arrange_move", track: { id: 10 }, placement: { clip: 3 }, start: 4, to_track: null };

test("before the drop the page shows the place, what is lost there and the words; the drop sends one move", async () => {
  await openSong();
  down(lane(), 610, inRow(1));
  move(lane(), 112, inRow(1));
  expect(boxes(".song-landing")).toEqual([["100px", "200px"]]);
  expect(boxes(".song-lost")).toEqual([["100px", "200px"]]);
  expect(boxes(".song-lifted")).toEqual([["600px", "200px"]]);
  expect([live(), document.querySelector(".song-told")?.textContent]).toEqual(["2 つを切る", "2 つを切る"]);
  expect(sent()).toEqual([]);
  up(lane(), 112, inRow(1));
  await settled();
  expect(sent()).toEqual([SENT]);
  expect(screen.getByText(/aoto --live arrange-move \S+ clip:3 4/u)).toBeDefined();
  expect([boxes(".song-landing"), live()]).toEqual([[], ""]);
});

test("until the answer comes the placement is drawn where it was dropped, with the others cut", async () => {
  await openSong();
  const answer = holdNextAnswer();
  down(lane(), 610, inRow(1));
  move(lane(), 112, inRow(1));
  up(lane(), 112, inRow(1));
  await settled();
  const dropped = [
    ["C1", "0px"],
    ["C3", "100px"],
    ["C2", "300px"],
  ];
  expect(names("T1")).toEqual(dropped);
  answering({ project: songProject([placement(1, 0, 4), placement(3, 4, 12), placement(2, 12, 16)], SECOND) });
  await act(async () => {
    answer();
    await settled();
  });
  expect(sent()).toEqual([SENT]);
});

test("refused, it goes back to where it was", async () => {
  await openSong();
  answering({ kind: "rejected", message: "no" });
  down(lane(), 610, inRow(1));
  move(lane(), 112, inRow(1));
  up(lane(), 112, inRow(1));
  await settled();
  expect(names("T1")).toEqual([
    ["C1", "0px"],
    ["C2", "200px"],
    ["C3", "600px"],
  ]);
});

test("onto another track it keeps its start, and the choice follows it if it was the chosen one", async () => {
  await openSong();
  down(lane(), 700, inRow(1));
  up(lane(), 700, inRow(1));
  answering({ project: songProject(FIRST.slice(0, 2), [...SECOND, placement(3, 24, 32)]) });
  down(lane(), 700, inRow(1));
  move(lane(), 701, inRow(2));
  expect(boxes(".song-landing")).toEqual([["600px", "200px"]]);
  up(lane(), 701, inRow(2));
  await settled();
  expect(sent()).toEqual([{ ...SENT, start: 24, to_track: { id: 11 } }]);
  expect(chosen()).toEqual([["T2", ["600px", "200px"]]]);
});

test("moving one that is not chosen opens nothing", async () => {
  await openSong();
  answering({ project: songProject(FIRST.slice(0, 2), [...SECOND, placement(3, 24, 32)]) });
  down(lane(), 700, inRow(1));
  move(lane(), 701, inRow(2));
  up(lane(), 701, inRow(2));
  await settled();
  expect(sent()).toHaveLength(1);
  expect(chosen()).toEqual([]);
});

test("a track of another kind shows that it cannot, and the drop sends nothing", async () => {
  await openSong();
  down(lane(), 700, inRow(1));
  move(lane(), 701, inRow(3));
  expect(document.querySelectorAll(".song-landing.refused")).toHaveLength(1);
  expect(live()).toContain("Voice には置けません");
  up(lane(), 701, inRow(3));
  await settled();
  expect(sent()).toEqual([]);
});

test("a press without a move opens it, and a move does not", async () => {
  await openSong();
  down(lane(), 700, inRow(1));
  move(lane(), 500, inRow(1));
  move(lane(), 700, inRow(1));
  up(lane(), 700, inRow(1));
  await settled();
  expect(chosen()).toEqual([]);
  down(lane(), 700, inRow(1));
  up(lane(), 702, inRow(1));
  await settled();
  expect(chosen()).toEqual([["T1", ["600px", "200px"]]]);
  expect(sent()).toEqual([]);
});

test("a quick flick goes where it was let go when nothing is lost there", async () => {
  await openSong();
  down(lane(), 610, inRow(1));
  up(lane(), 410, inRow(1));
  await settled();
  expect(sent()).toEqual([{ ...SENT, start: 16 }]);
});

test("let go at another place than the one shown, nothing unseen is cut", async () => {
  await openSong();
  down(lane(), 610, inRow(1));
  move(lane(), 410, inRow(1));
  up(lane(), 112, inRow(1));
  await settled();
  expect(sent()).toEqual([]);
});

test("over the ruler or below the rows it stays on its own track", async () => {
  await openSong();
  for (const y of [5, 500]) {
    down(lane("T2"), 10, inRow(2));
    move(lane("T2"), 210, y);
    expect(boxes(".song-row:nth-of-type(4) .song-landing"), `${y}`).toEqual([["200px", "400px"]]);
    fireEvent.keyDown(document.body, { key: "Escape" });
  }
  await settled();
  expect(sent()).toEqual([]);
});

test("a row hidden under the panel below is not a place to drop", async () => {
  await openSong();
  // 見えているのは、目盛りと 2 行だけ。
  showRows(3 * ROW);
  down(lane("T2"), 10, inRow(2));
  move(lane("T2"), 210, inRow(3));
  expect([document.querySelectorAll(".song-landing.refused").length, live()]).toEqual([0, ""]);
});

test.each<[string, () => void]>([
  ["Escape", () => void fireEvent.keyDown(document.body, { key: "Escape" })],
  ["a lost pointer", () => void fireEvent.pointerCancel(lane(), POINTER)],
  ["the window going behind", () => void fireEvent.blur(window)],
  ["the other page", () => void fireEvent.click(screen.getByRole("button", { name: "Session" }))],
  [
    "a change of the song by another",
    () => {
      external({ project: songProject([...FIRST.slice(0, 2), placement(3, 20, 28)], SECOND) }, { op: "show" });
    },
  ],
])("a drag ended by %s sends nothing and shows nothing more", async (_, end) => {
  await openSong();
  const row = lane();
  down(row, 610, inRow(1));
  move(row, 112, inRow(1));
  act(end);
  up(row, 112, inRow(1));
  await settled();
  expect(sent()).toEqual([]);
  expect(document.querySelector(".song-landing, .song-lost, .song-told")).toBeNull();
});
