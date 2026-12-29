// 曲の時間の線を、手とキーで直すこと: 1 つの動きが依頼 1 つ、格子は見えている目盛り、ドラッグは拡大と配置のドラッグに耐える。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { yOf } from "../logic/laneDrawing";
import { external } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { sentAll } from "./clipHarness";
import { at, laneFor, VOLUME } from "./laneFixtures";
import { inPanel, openLine, picked, plot, pull } from "./songLineHarness";
import { lined } from "./songLineRole";

vi.mock(import("../api"));

const LINE = { target: VOLUME, points: [at(0, -12), at(8, 0), at(16, -6)] };
const REFS = { track: { id: 10 }, scene: "song", target: { type: "track_mix", param: "volume_db" } };
const { scale } = laneFor(VOLUME);
/** 値 `db` の、絵の中での高さ (px)。 */
const y = (db: number) => yOf(scale.heightOf(db));
const commands = () => sentAll().map(({ command }) => command);
const reading = () => inPanel().getAllByRole("status")[0]?.textContent;
/** 配置のあるところの帯の、左の端と幅。 */
const bands = () =>
  [...document.querySelectorAll<HTMLElement>(".song-line-band")].map(({ style }) => [style.left, style.width]);
const path = () => plot().querySelector(".lane-line")?.getAttribute("d");

test("a point is put on the grid of the song at this zoom, and each move of the hand is one request", async () => {
  await openLine(lined([LINE]));
  // 32 拍 = 800 px。この拡大では、目盛りは 4 拍ごと。
  await pull([610, y(3)], [610, y(3)]);
  expect(commands()).toMatchObject([{ type: "envelope_set_point", ...REFS, point: { beat: 24 } }]);
  expect(reading()).toMatch(/^点 4 \/ 4 · 24 拍目/u);
  await pull([200, y(0)], [390, y(0)]);
  expect(commands()).toHaveLength(2);
  expect(commands()[1]).toMatchObject({ type: "envelope_move_point", ...REFS, point: 2 });
});

test("the arrows zoom nothing but move the chosen point, and + zooms both the song and the line", async () => {
  const user = await openLine(lined([LINE]));
  await user.keyboard("+");
  expect(document.querySelectorAll(".song-line-bar").length).toBeGreaterThan(0);
  await user.keyboard("0");
  await pull([200, y(0)], [200, y(0)]);
  await user.keyboard("{ArrowRight}");
  await settled();
  expect(commands()).toMatchObject([{ type: "envelope_move_point", ...REFS, point: 2, beat: 12 }]);
});

test("a drag goes on over a zoom, and lands where the pointer is", async () => {
  const user = await openLine(lined([LINE]));
  down(plot(), 200, y(0));
  move(plot(), 300, y(0));
  await settled();
  await user.keyboard("+");
  // 16 拍が 800 px: 8 拍目から 24 拍目まで。
  move(plot(), 200, y(0));
  up(plot(), 200, y(0));
  await settled();
  expect(commands()).toMatchObject([{ type: "envelope_move_point", ...REFS, point: 2, beat: 12 }]);
});

test("a placement that is dragged takes its band along, and leaves the line where it is", async () => {
  await openLine(lined([LINE]));
  const row = screen.getByRole("list", { name: /^Bass の曲/u });
  const before = path();
  expect(bands()).toEqual([
    ["0px", "200px"],
    ["200px", "200px"],
  ]);
  down(row, 300);
  move(row, 600);
  await settled();
  expect(bands()).toEqual([
    ["0px", "200px"],
    ["500px", "200px"],
  ]);
  expect(path()).toBe(before);
  up(row, 600);
  await settled();
  expect(commands().map(({ type }) => type)).toEqual(["arrange_move"]);
});

test("the line of a track that is gone gives way to the first track, and a drag ends there", async () => {
  await openLine(lined([LINE]));
  down(plot(), 200, y(0));
  move(plot(), 300, y(0));
  await settled();
  act(() => {
    external({ project: { ...lined(), tracks: lined().tracks.slice(1) }, revision: 1 }, { op: "show" });
  });
  await settled();
  expect(picked("線のトラック")).toBe("Lead");
  up(plot(), 300, y(0));
  await settled();
  expect(commands()).toEqual([]);
});

test("presses of an arrow are one step of undo, and a drag is another", async () => {
  const user = await openLine(lined([LINE]));
  await pull([400, y(-6)], [400, y(-6)]);
  await user.keyboard("{ArrowRight}{ArrowRight}");
  await settled();
  await pull([200, y(0)], [300, y(0)]);
  const gestures = sentAll().map(({ gesture }) => gesture);
  expect(gestures).toHaveLength(3);
  expect(gestures[0]).toBeDefined();
  expect(gestures[1]).toBe(gestures[0]);
  expect(gestures[2]).toBeUndefined();
});
