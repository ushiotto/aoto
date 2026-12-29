// ラックのマクロを、画面から足す・回す・名前を変える・消す・先を外す。終わったあとのフォーカスと、失った先のことわり。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, requests, sent } from "./appHarness";
import { CHAIN, dial, down, move, panel, press, settled, up } from "./chainHarness";
import { NEW_MACRO } from "./macroRole";
import { chainOfRack, macroOf, rackOf } from "./rackFixtures";
import { openRacks, songWith } from "./rackScene";

vi.mock(import("../api"));

const [, drive = 0, crush = 0] = CHAIN.map(({ id }) => id);
const BARE = rackOf(70, chainOfRack(71, [drive, crush]));
const PUSH = macroOf(90, [{ device: drive, param: "drive_db", from: 0, to: 24 }], { name: "Push", value: 0.25 });
const RACK = { ...BARE, macros: [PUSH, macroOf(91)] };
const NAME = "Bass ラック 1 マクロ 1 Push";
const at = { track: { id: 10 }, macro: { id: 90 } };
const button = (name: string) => panel().getByRole("button", { name });
/** 送った編集の合言葉。 */
const gestures = () => requests().flatMap((request) => ("gesture" in request ? [request.gesture] : []));
const commands = () => requests().filter(({ op }) => op === "dispatch");

test("an added macro has the focus and its drawer is open; a rack without macros shows no row", async () => {
  await openRacks([BARE]);
  expect(document.querySelector(".rack-macros")).toBeNull();
  press("Bass ラック 1 にマクロを足す");
  await settled();
  expect(sent()).toEqual({ type: "macro_add", track: { id: 10 }, rack: { id: 70 }, name: null });
  expect(document.activeElement).toBe(dial("Bass ラック 1 マクロ 1"));
  expect(document.activeElement?.closest(`[data-key-owner="macro:${NEW_MACRO}"]`)).not.toBeNull();
  expect(panel().getByText("回す先は、まだない")).toBeDefined();
});

test("the ninth is refused with the reason, and nothing is sent", async () => {
  await openRacks([{ ...BARE, macros: Array.from({ length: 8 }, (_, index) => macroOf(200 + index)) }]);
  expect(button("Bass ラック 1 にマクロを足す").getAttribute("aria-description")).toMatch(/8 個/u);
  press("Bass ラック 1 にマクロを足す");
  await settled();
  expect(commands()).toEqual([]);
});

test("a drag turns the macro and, on the screen, its target, in one gesture", async () => {
  await openRacks([RACK]);
  press("Bass 2 Drive");
  const knob = dial(NAME);
  down(knob, 0);
  move(knob, 50);
  expect(dial(NAME).getAttribute("aria-valuetext")).toBe("50 %");
  expect(dial("Bass 2 Drive Drive").getAttribute("aria-valuetext")).toBe("12 dB");
  move(knob, 100);
  up(knob, 100);
  await settled();
  expect(sent()).toEqual({ type: "macro_set", ...at, value: 0.75 });
  expect(new Set(gestures()).size).toBe(1);
  expect(gestures()[0]).toMatch(/macro:90/u);
});

test("a macro is typed in percent and stepped by the arrows", async () => {
  await openRacks([RACK]);
  fireEvent.doubleClick(dial(NAME));
  const field = screen.getByRole("textbox", { name: `${NAME} の新しい値` });
  expect(field).toHaveProperty("value", "25");
  fireEvent.change(field, { target: { value: "80 %" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await settled();
  expect(sent()).toEqual({ type: "macro_set", ...at, value: 0.8 });
  dial(NAME).focus();
  fireEvent.keyDown(dial(NAME), { key: "ArrowRight" });
  await settled();
  expect(sent()).toEqual({ type: "macro_set", ...at, value: 0.85 });
});

test("the drawer names, unmaps and removes; the focus always has a place", async () => {
  await openRacks([RACK]);
  press(`${NAME} の設定`);
  expect(button(`${NAME} の設定`).getAttribute("aria-expanded")).toBe("true");
  expect(panel().getByText("0 dB – 24 dB")).toBeDefined();
  press(`${NAME} の名前を変える`);
  const field = screen.getByRole("textbox", { name: `${NAME} の新しい名前` });
  fireEvent.change(field, { target: { value: "Pull" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await settled();
  const PULL = "Bass ラック 1 マクロ 1 Pull";
  expect(sent()).toEqual({ type: "macro_rename", ...at, name: "Pull" });
  expect(document.activeElement).toBe(button(`${PULL} の名前を変える`));
  press(`${PULL} から 2 Drive Drive を外す`);
  await settled();
  expect(sent()).toEqual({ type: "macro_unmap", ...at, device: { id: drive }, param: "drive_db" });
  expect(document.activeElement).toBe(button(`${PULL} の名前を変える`));
  press(`${PULL} を消す`);
  await settled();
  expect(sent()).toEqual({ type: "macro_remove", ...at });
  expect(document.activeElement).toBe(dial("Bass ラック 1 マクロ 1"));
  press("Bass ラック 1 マクロ 1 の設定");
  press("Bass ラック 1 マクロ 1 を消す");
  await settled();
  expect(document.activeElement).toBe(button("Bass ラック 1 にマクロを足す"));
});

test("a target lost by an edit from anywhere is told until the next edit", async () => {
  await openRacks([RACK]);
  const lost = { track: 10, rack: 70, macro: 90, device: crush, param: "crush_bits" } as const;
  act(() => {
    external({ project: songWith([RACK]), revision: 9, dropped_macro_targets: [lost] }, { op: "show" });
  });
  expect(panel().getByRole("status").textContent).toBe("Push: Crush Bits が外れた。⌘Z で戻る");
  act(() => {
    external({ project: songWith([RACK]), revision: 10, dropped_macro_targets: [] }, { op: "show" });
  });
  expect(document.querySelector(".macro-loss")).toBeNull();
});
