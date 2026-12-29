// マクロの先を、つまみを押すか、一覧から選ぶ。範囲を直す。ずれの印。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { PRESSES } from "../hooks/usePresses";
import { external, requests, sent } from "./appHarness";
import { CHAIN, dial, down, panel, press, settled, up } from "./chainHarness";
import { chainOfRack, macroOf, rackOf } from "./rackFixtures";
import { openRacks, songWith } from "./rackScene";

vi.mock(import("../api"));

const [, drive = 0, crush = 0] = CHAIN.map(({ id }) => id);
const DB = { device: drive, param: "drive_db", from: 0, to: 24 } as const;
const RACK = {
  ...rackOf(70, chainOfRack(71, [drive, crush])),
  macros: [macroOf(90, [], { name: "Push" }), macroOf(91)],
};
const mapped = (value: number) => ({ ...RACK, macros: [macroOf(90, [DB], { name: "Push", value }), macroOf(91)] });
/** Drive が 12 dB のチェーン。 */
const LOUD = CHAIN.map((device) => Object.assign({}, device, device.id === drive && { drive_db: 12 }));
const PUSH = "Bass ラック 1 マクロ 1 Push";
const DRIVE = "Bass 2 Drive Drive";
const button = (name: string) => panel().getByRole("button", { name });
const field = (name: string) => panel().getByRole("textbox", { name });
const click = (on: HTMLElement) => {
  down(on, 0);
  up(on, 0);
  fireEvent.click(on, { detail: 1 });
};
const knob = () => dial(PUSH);
const mode = () => PRESSES.now().mode.kind;
const chosen = { type: "macro_map", track: { id: 10 }, macro: { id: 90 }, device: { id: drive }, param: "drive_db" };

test("Map: a pressed knob becomes a target over its whole range, and is not turned", async () => {
  await openRacks([RACK]);
  press("Bass 2 Drive");
  press(`${PUSH} の設定`);
  press(`${PUSH} の先を、つまみを押して選ぶ`);
  expect(dial(DRIVE).className).toContain("pickable");
  click(dial(DRIVE));
  await settled();
  expect(sent()).toEqual({ ...chosen, from: null, to: null });
  // 続けて選べる。もう先のものを押すと、終えて、その行へ移る。
  expect(mode()).toBe("macro");
  click(dial(DRIVE));
  await settled();
  expect(mode()).toBe("edit");
  expect(document.activeElement).toBe(field(`${PUSH} が 0 % のときの 2 Drive Drive`));
  expect(dial(DRIVE).getAttribute("title")).toContain("マクロ Push が回す");
});

test("Map ends with its drawer, its macro or Escape, and starting another moves it", async () => {
  await openRacks([RACK]);
  const begin = () => {
    press(`${PUSH} の先を、つまみを押して選ぶ`);
    expect(mode()).toBe("macro");
  };
  press(`${PUSH} の設定`);
  begin();
  press(`${PUSH} の設定`);
  expect(mode()).toBe("edit");
  press(`${PUSH} の設定`);
  button(`${PUSH} の先を、つまみを押して選ぶ`).focus();
  begin();
  expect(document.activeElement).toBe(button("終える"));
  fireEvent.keyDown(button("終える"), { key: "Escape" });
  expect(mode()).toBe("edit");
  expect(document.activeElement).toBe(button(`${PUSH} の先を、つまみを押して選ぶ`));
  begin();
  act(() => {
    external({ project: songWith([{ ...RACK, macros: [macroOf(91)] }]), revision: 9 }, { op: "show" });
  });
  expect(mode()).toBe("edit");
});

test("the list chooses without a press, and a range is typed by one side or turned around", async () => {
  await openRacks([RACK]);
  press(`${PUSH} の設定`);
  fireEvent.change(panel().getByRole("combobox", { name: `${PUSH} の先を選ぶ` }), {
    target: { value: `${drive}:drive_db` },
  });
  await settled();
  expect(sent()).toEqual({ ...chosen, from: null, to: null });
  const high = field(`${PUSH} が 100 % のときの 2 Drive Drive`);
  high.focus();
  fireEvent.change(high, { target: { value: "24 dB" } });
  fireEvent.keyDown(high, { key: "Enter" });
  await settled();
  expect(sent()).toEqual({ ...chosen, from: null, to: 24 });
  press(`${PUSH} の 2 Drive Drive の向きを逆にする`);
  await settled();
  expect(sent()).toEqual({ ...chosen, from: 24, to: 0 });
});

test("a target turned by hand marks the macro in sign and words, until the macro is turned", async () => {
  await openRacks([mapped(0)]);
  expect(knob().textContent).not.toContain("≠");
  press("Bass 2 Drive");
  dial(DRIVE).focus();
  fireEvent.keyDown(dial(DRIVE), { key: "ArrowRight" });
  await settled();
  expect(knob().textContent).toContain("≠");
  expect(knob().getAttribute("aria-valuetext")).toContain("2 Drive Drive が、マクロの位置からずれている");
  knob().focus();
  fireEvent.keyDown(knob(), { key: "ArrowRight" });
  await settled();
  expect(knob().textContent).not.toContain("≠");
});

test("the first target puts the macro where the knob stands, so nothing has drifted; one outside the range has", async () => {
  await openRacks([RACK], LOUD);
  press(`${PUSH} の設定`);
  fireEvent.change(panel().getByRole("combobox", { name: `${PUSH} の先を選ぶ` }), {
    target: { value: `${drive}:drive_db` },
  });
  await settled();
  expect(knob().getAttribute("aria-valuetext")).toBe("25 %");
  expect(knob().textContent).not.toContain("≠");
  // 値の外へ範囲を狭めれば、位置は動かず、ずれている。
  const low = field(`${PUSH} が 0 % のときの 2 Drive Drive`);
  low.focus();
  fireEvent.change(low, { target: { value: "20" } });
  fireEvent.keyDown(low, { key: "Enter" });
  await settled();
  expect(knob().getAttribute("aria-valuetext")).toMatch(/^25 %。.*ずれている/u);
});

test("MIDI learn takes the knob of a macro, and the Map of a macro does not", async () => {
  const user = await openRacks([mapped(0.5)]);
  press(`${PUSH} の設定`);
  press(`${PUSH} の先を、つまみを押して選ぶ`);
  expect(knob().className).not.toContain("pickable");
  click(knob());
  await settled();
  expect(requests()).toEqual([]);
  expect(mode()).toBe("macro");
  await user.click(screen.getByRole("button", { name: "音声の設定" }));
  await user.click(screen.getByRole("button", { name: "Map" }));
  await user.click(screen.getByRole("button", { name: "割り当てる" }));
  await user.click(knob());
  await settled();
  const target = { type: "macro", track: { id: 10 }, macro: { id: 90 } };
  expect(requests()).toMatchObject([{ op: "midi_learn", target }]);
});
