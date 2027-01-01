// 点のあいだの線を曲げること: ⌥ を押しながら引く、⌥↑ / ⌥↓、打ち込む。どれも依頼 1 つで、クリップの線でも曲の線でも同じ。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { PLOT, yOf } from "../logic/laneDrawing";
import { down, hold, move, settled, up } from "./chainHarness";
import { sentAll } from "./clipHarness";
import { at, CUTOFF, drawn, laneFor, VOLUME } from "./laneFixtures";
import { changed, drag, lane, openLane, plot, reading } from "./laneHarness";
import { inPanel, openLine, plot as songPlot } from "./songLineHarness";
import { lined } from "./songLineRole";

vi.mock(import("../api"));

const ALT = { altKey: true };
/** 曲がりを 0.25 替える、縦の動き (px)。 */
const QUARTER = (PLOT.height - 2 * PLOT.pad) / 4;
const { scale } = laneFor(CUTOFF);
const y = (hz: number) => yOf(scale.heightOf(hz));
const commands = () => sentAll().map(({ command }) => command);
const shapes = () =>
  commands().map((command) => {
    if (command.type === "envelope_set_point") return command.point.shape;
    return command.type === "envelope_set" ? command.points.map(({ shape }) => shape) : command.type;
  });
const line = () => plot().querySelector(".lane-line")?.getAttribute("d");
const bending = () => plot().classList.contains("bending");

test("an Option-drag bends the line under it, up is up, and sends one request when it is let go", async () => {
  await openLane();
  const before = line();
  down(plot(), 50, 60, ALT);
  move(plot(), 50, 60 - QUARTER, ALT);
  await settled();
  expect(line()).not.toBe(before);
  expect(bending()).toBe(true);
  expect(commands()).toEqual([]);
  up(plot(), 50, 60 - QUARTER, ALT);
  await settled();
  // 下がる線 (2 つめ) も、上へ引けば上へ曲がる。
  await drag([150, 60], [150, 60 - QUARTER], ALT);
  expect(commands()).toMatchObject([
    { type: "envelope_set_point", point: { beat: 0, value: 200, shape: { curve: 0.25 } } },
    { type: "envelope_set_point", point: { beat: 1, value: 800, shape: { curve: 0.25 } } },
  ]);
  expect(sentAll().map(({ gesture }) => gesture)).toEqual([undefined, undefined]);
});

test("a drag that comes back, Escape, and a change from outside send nothing", async () => {
  const user = await openLane();
  const before = line();
  down(plot(), 50, 40, ALT);
  move(plot(), 50, 10, ALT);
  move(plot(), 50, 40, ALT);
  up(plot(), 50, 40, ALT);
  await settled();
  expect(line()).toBe(before);
  down(plot(), 50, 40, ALT);
  move(plot(), 50, 10, ALT);
  await user.keyboard("{Escape}");
  up(plot(), 50, 10, ALT);
  await settled();
  expect(line()).toBe(before);
  down(plot(), 50, 40, ALT);
  move(plot(), 50, 10, ALT);
  changed(drawn([{ target: CUTOFF, points: [at(0, 300), at(1, 800), at(2, 400)] }]), 1);
  up(plot(), 50, 10, ALT);
  await settled();
  expect(commands()).toEqual([]);
});

test("Option on a hold, or after the last point, does nothing: it adds no point", async () => {
  await openLane(drawn([{ target: CUTOFF, points: [at(1, 200, "hold"), at(2, 800), at(3, 400)] }]));
  await drag([50, 40], [50, 10], ALT);
  await drag([150, 40], [150, 10], ALT);
  await drag([350, 40], [350, 10], ALT);
  expect(commands()).toEqual([]);
});

test("a drag on one of several chosen lines bends them all, from their own bends", async () => {
  await openLane(
    drawn([{ target: CUTOFF, points: [at(0, 200, { curve: 0.9 }), at(1, 800, { curve: -0.5 }), at(2, 400)] }]),
  );
  await drag([0, y(200)], [0, y(200)]);
  await drag([100, y(800)], [100, y(800)], { shiftKey: true });
  await drag([150, 60], [150, 60 - QUARTER], ALT);
  expect(shapes()).toEqual([[{ curve: 1 }, { curve: -0.25 }, "linear"]]);
});

/** 2 度めの押しで、手が滑る。 */
const twice = async () => {
  down(plot(), 50, 40, ALT);
  up(plot(), 50, 40, ALT);
  down(plot(), 50, 40, ALT);
  move(plot(), 50, 10, ALT);
  up(plot(), 50, 10, ALT);
  await settled();
};

test("an Option-double-click makes the line straight in one step, even with a shaky second press", async () => {
  await openLane(drawn([{ target: CUTOFF, points: [at(0, 200, { curve: 0.5 }), at(1, 800)] }]));
  await twice();
  expect(shapes()).toEqual(["linear"]);
  // もうまっすぐなら、何も送らない。
  await twice();
  expect(shapes()).toEqual(["linear"]);
});

test("the keys bend by 5 %, with Shift by 1 %, as one undo step for as long as the choice is the same", async () => {
  const user = await openLane();
  plot().focus();
  await user.keyboard("{Meta>}{ArrowRight}{/Meta}");
  const release = hold();
  await user.keyboard("{Alt>}{ArrowUp}{ArrowUp}{Shift>}{ArrowDown}{/Shift}{/Alt}");
  await release();
  expect(shapes()).toEqual([{ curve: 0.05 }, { curve: 0.1 }, { curve: 0.09 }]);
  const [first, second, third] = sentAll().map(({ gesture }) => gesture);
  expect(first).toBeDefined();
  expect([second, third]).toEqual([first, first]);
  await user.keyboard("{Meta>}{ArrowRight}{/Meta}{Alt>}{ArrowDown}{/Alt}");
  await settled();
  expect(shapes()[3]).toEqual({ curve: -0.05 });
  expect(sentAll()[3]?.gesture).not.toBe(first);
  // 3 つめは段: 何も起きない。
  await user.keyboard("{Meta>}{ArrowRight}{/Meta}{Alt>}{ArrowUp}{/Alt}");
  await settled();
  expect(commands()).toHaveLength(4);
});

test("two different groups of lines are two undo steps, though both write the whole line", async () => {
  const user = await openLane(drawn([{ target: CUTOFF, points: [0, 1, 2, 3].map((beat) => at(beat, 200)) }]));
  plot().focus();
  await user.keyboard("{Meta>}{ArrowRight}{Shift>}{ArrowRight}{/Shift}{/Meta}{Alt>}{ArrowUp}{/Alt}");
  await user.keyboard("{Meta>}{ArrowRight}{Shift>}{ArrowLeft}{/Shift}{/Meta}{Alt>}{ArrowUp}{/Alt}");
  await settled();
  expect(commands().map(({ type }) => type)).toEqual(["envelope_set", "envelope_set"]);
  const [first, second] = sentAll().map(({ gesture }) => gesture);
  expect(first).toBeDefined();
  expect(second).not.toBe(first);
});

test("the bend can be typed, 0 is straight, and a hold has no field", async () => {
  const user = await openLane();
  plot().focus();
  await user.keyboard("{Meta>}{ArrowRight}{/Meta}");
  const type = async (text: string) => {
    await user.click(lane().getByRole("button", { name: "次の点までの曲がりを打ち込む" }));
    const field = lane().getByRole("textbox", { name: "次の点までの新しい曲がり" });
    await user.clear(field);
    await user.type(field, `${text}{Enter}`);
    await settled();
  };
  await type("-50");
  expect(lane().getByRole("option", { name: /、曲線 下へ 50 %$/u })).toBeDefined();
  expect(document.activeElement).toBe(plot());
  await type("-50 %");
  await type("bent");
  await type("0");
  // 範囲の外は、直さずに送る: わけは、アプリが言う。
  await type("150");
  expect(shapes()).toEqual([{ curve: -0.5 }, "linear", { curve: 1.5 }]);
  await user.keyboard("{Meta>}{ArrowRight}{ArrowRight}{/Meta}");
  expect(lane().queryByRole("button", { name: "次の点までの曲がりを打ち込む" })).toBeNull();
});

test("holding Option over a line says that it bends, also without moving the pointer", async () => {
  const user = await openLane();
  move(plot(), 50, 40);
  expect(bending()).toBe(false);
  await user.keyboard("{Alt>}");
  expect(bending()).toBe(true);
  expect(reading()).toContain("点 1 から 2 の線");
  await user.keyboard("{/Alt}");
  expect(bending()).toBe(false);
  move(plot(), 250, 40, ALT);
  expect(bending()).toBe(false);
});

test("a line of the song bends the same way, and the keys never reach the placements behind it", async () => {
  const user = await openLine(lined([{ target: VOLUME, points: [at(0, -12), at(8, 0), at(16, -6)] }]));
  await user.keyboard("{Alt>}{ArrowUp}{ArrowDown}{/Alt}");
  await settled();
  expect(commands()).toEqual([]);
  down(songPlot(), 100, 60, ALT);
  move(songPlot(), 100, 60 - QUARTER, ALT);
  up(songPlot(), 100, 60 - QUARTER, ALT);
  await settled();
  await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
  await settled();
  expect(commands()).toMatchObject([
    { type: "envelope_set_point", scene: "song", point: { beat: 0, shape: { curve: 0.25 } } },
    { type: "envelope_set_point", scene: "song", point: { beat: 0, shape: { curve: 0.3 } } },
  ]);
  expect(inPanel().getByRole("option", { name: /曲線 上へ 30 %$/u })).toBeDefined();
  expect(screen.getByText(/envelope-set-point .*0:-12:0\.3/u)).toBeDefined();
});
