// エンベロープの欄: 1 回の操作は依頼 1 つ・Undo の 1 段で、ドラッグは、付いていたものより長く続かない。キーボードだけでも描ける。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { yOf } from "../logic/laneDrawing";
import { laneKey } from "../logic/laneValues";
import { down, hold, move, settled, up } from "./chainHarness";
import { sentAll } from "./clipHarness";
import { playing } from "./fixtures";
import { at, CUTOFF, drawn, FILTER, laneFor, PAN, VOLUME } from "./laneFixtures";
import { changed, drag, lane, openLane, picker, plot, POINTS, reading, SONG } from "./laneHarness";

vi.mock(import("../api"));

const { scale } = laneFor(CUTOFF);
/** 値 `hz` の、絵の中での高さ (px)。 */
const y = (hz: number) => yOf(scale.heightOf(hz));
const REFS = {
  track: { id: 10 },
  scene: { clip: 50 },
  target: { type: "device_param", device: { id: 1004 }, param: "cutoff_hz" },
};
const commands = () => sentAll().map(({ command }) => command);
const button = (name: string | RegExp) => lane().getByRole("button", { name });

test("the first drag draws the first point: one request, sent when it is let go", async () => {
  await openLane(drawn([]));
  expect(reading()).toBe("点なし (押すと足す)");
  down(plot(), 100, y(300));
  move(plot(), 200, y(3000));
  await settled();
  expect(commands()).toEqual([]);
  up(plot(), 200, y(3000));
  await settled();
  expect(commands()).toHaveLength(1);
  expect(commands()[0]).toMatchObject({ type: "envelope_set_point", ...REFS, point: { beat: 2, shape: "linear" } });
  expect(sentAll()[0]?.gesture).toBeUndefined();
  expect(reading()).toMatch(/^点 1 \/ 1 · 2 拍目/u);
  expect(
    screen.getByText(/envelope-set-point id:10 clip:50 device:id:1004:cutoff_hz|envelope-set-point/u),
  ).toBeDefined();
});

test("a double click adds one point, even before the first answer has arrived", async () => {
  await openLane();
  const release = hold();
  for (const _ of [1, 2]) {
    down(plot(), 300, y(2000));
    up(plot(), 300, y(2000));
  }
  await release();
  expect(commands()).toHaveLength(1);
  expect(reading()).toMatch(/^点 4 \/ 4/u);
});

test("each drag is an undo step of its own, and one that changes nothing sends nothing", async () => {
  await openLane();
  await drag([100, y(800)], [150, y(800)]);
  await drag([150, y(800)], [175, y(800)]);
  expect(sentAll()).toEqual([
    { command: { type: "envelope_move_point", ...REFS, point: 2, beat: 1.5, value: 800 }, gesture: undefined },
    { command: { type: "envelope_move_point", ...REFS, point: 2, beat: 1.75, value: 800 }, gesture: undefined },
  ]);
  await drag([175, y(800)], [175, y(800)]);
  expect(sentAll()).toHaveLength(2);
});

test("⇧ chooses up to a point, and the group moves with one request", async () => {
  await openLane();
  await drag([0, y(200)], [0, y(200)]);
  await drag([200, y(400)], [200, y(400)], { shiftKey: true });
  expect(reading()).toBe("点 1–3 / 3 · 0 拍目");
  await drag([100, y(800)], [150, y(800)]);
  expect(commands()).toEqual([
    { type: "envelope_set", ...REFS, points: [at(0.5, 200), at(1.5, 800), at(2.5, 400, "hold")] },
  ]);
  // 押すだけなら、その点だけを選ぶ。
  await drag([150, y(800)], [150, y(800)]);
  expect(reading()).toMatch(/^点 2 \/ 3/u);
});

test("a drag ends when the envelope changes under it, or with Escape", async () => {
  const user = await openLane();
  down(plot(), 100, y(800));
  move(plot(), 150, y(800));
  changed(drawn([{ target: CUTOFF, points: [at(0, 200), at(1, 900), at(2, 400)] }]), 1);
  up(plot(), 150, y(800));
  await settled();
  down(plot(), 100, y(900));
  move(plot(), 150, y(900));
  await user.keyboard("{Escape}");
  up(plot(), 150, y(900));
  await settled();
  expect(commands()).toEqual([]);
  expect(plot().classList.contains("dragging")).toBe(false);
});

test("the keyboard does it all: choose, move, extend, type, delete", async () => {
  const user = await openLane();
  plot().focus();
  await user.keyboard("{Meta>}{ArrowRight}{ArrowRight}{/Meta}");
  expect(plot().getAttribute("aria-activedescendant")).toBe(lane().getByRole("option", { name: /^1 拍目、800/u }).id);
  await user.keyboard("{ArrowRight}{ArrowRight}");
  await settled();
  const [one, two] = sentAll();
  expect([one?.command, two?.command]).toMatchObject([
    { type: "envelope_move_point", point: 2, beat: 1.25 },
    { type: "envelope_move_point", point: 2, beat: 1.5 },
  ]);
  // 続けて押した矢印は、Undo の 1 段。
  expect(one?.gesture).toBeDefined();
  expect(one?.gesture).toBe(two?.gesture);
  await user.keyboard("{Enter}");
  const field = lane().getByRole("textbox", { name: "選んだ点の新しい値" });
  expect(document.activeElement).toBe(field);
  await user.clear(field);
  await user.keyboard("1200{Enter}");
  await settled();
  expect(document.activeElement).toBe(plot());
  expect(sentAll()[2]).toEqual({
    command: { type: "envelope_move_point", ...REFS, point: 2, beat: 1.5, value: 1200 },
    gesture: undefined,
  });
  await user.keyboard("{Meta>}{Shift>}{ArrowRight}{/Shift}{/Meta}");
  expect(lane().getAllByRole("option", { selected: true })).toHaveLength(2);
  await user.keyboard("{Backspace}");
  await settled();
  expect(sentAll()[3]?.command).toEqual({ type: "envelope_set", ...REFS, points: [at(0, 200)] });
  expect(reading()).toBe("1 点");
  await user.keyboard("{Meta>}a{/Meta}{Delete}");
  await settled();
  expect(sentAll()[4]?.command).toEqual({ type: "envelope_clear", ...REFS });
  expect(document.activeElement).toBe(plot());
});

test("the buttons add, reshape and remove, each with one request", async () => {
  const user = await openLane();
  await user.click(button("＋ 点"));
  await settled();
  expect(reading()).toMatch(/^点 4 \/ 4 · 3 拍目/u);
  await user.click(button("次の点まで段にする"));
  await settled();
  await user.click(button("× 点"));
  await settled();
  await user.click(button("線を消す"));
  await settled();
  expect(commands()).toEqual([
    { type: "envelope_set_point", ...REFS, point: at(3, 400, "hold") },
    { type: "envelope_set_point", ...REFS, point: at(3, 400) },
    { type: "envelope_remove_point", ...REFS, point: 4 },
    { type: "envelope_clear", ...REFS },
  ]);
  expect(button("線を消す")).toHaveProperty("disabled", true);
});

test("a parameter of choices holds, and its value is chosen from a list", async () => {
  const user = await openLane(drawn([{ target: FILTER, points: [at(0, "off", "hold")] }]), FILTER);
  await drag([0, 74], [0, 74]);
  await user.selectOptions(lane().getByRole("combobox", { name: "選んだ点の値" }), "lowpass");
  await settled();
  expect(commands()).toMatchObject([{ type: "envelope_move_point", point: 1, beat: 0, value: "lowpass" }]);
  expect(lane().queryByRole("button", { name: /^次の点まで/u })).toBeNull();
});

test("the value under the pointer is read in the unit of the knob, until the pointer leaves", async () => {
  await openLane(drawn([{ target: PAN, points: [at(0, 0)] }]), PAN);
  move(plot(), 201, 40);
  expect(reading()).toBe("2 拍目 · C");
  fireEvent.pointerLeave(plot());
  expect(reading()).toBe("1 点");
});

test("the picker marks what is drawn, and the lane goes with its target", async () => {
  await openLane();
  expect(picker().querySelector(`option[value="${laneKey(CUTOFF)}"]`)?.textContent).toMatch(/^● 4 Filter/u);
  expect(picker().querySelector(`option[value="${laneKey(VOLUME)}"]`)?.textContent).toBe("Bass 音量");
  changed(drawn([], { devices: [] }), 1);
  expect(screen.queryByRole("listbox", { name: "エンベロープの点" })).toBeNull();
});

test("points beyond the end are counted", async () => {
  await openLane(drawn([{ target: CUTOFF, points: [...POINTS, at(5, 1), at(6, 1)] }]));
  expect(lane().getByText("2 点は、クリップの終わりより後ろ")).toBeDefined();
});

test("a knob an envelope moves says so while the clip sounds, and keeps showing its own value", async () => {
  const moved = playing(10, 50);
  const user = await openLane(SONG, CUTOFF, { ...moved, playhead: { ...moved.playhead, rolling: true } });
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  await user.click(screen.getByRole("button", { name: "Bass 4 Filter" }));
  const cutoff = screen.getByRole("slider", { name: "Bass 4 Filter Cutoff" });
  expect(cutoff.getAttribute("aria-valuetext")).toMatch(/^1.*。いまはエンベロープが動かしています/u);
  expect(screen.getByRole("slider", { name: /Bass 4 Filter Res/u }).getAttribute("aria-valuetext")).not.toMatch(
    /エンベロープ/u,
  );
});
