// トラックの LFO の段: 先をつまみで選ぶ、量を動かす、消したあとのフォーカス、いまの値の印。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Command, Lfo, Request, View } from "../types";
import { answering, external, gestureKey, renderApp, requests, serve } from "./appHarness";
import { chainApp, down, move, settled, up } from "./chainHarness";
import { view } from "./fixtures";
import { HOLD, lfo, lfoSong } from "./lfoFixtures";
import { openStrip } from "./lfoScreens";
import { press } from "./screenSteps";

vi.mock(import("../api"));

const PAN_DEPTH = "LFO 1 が パン を動かす量";
const MAP = "LFO 1 の先を、つまみを押して選ぶ";
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const dial = (name: string) => screen.getByRole("slider", { name });
const dispatched = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const pickable = () => document.querySelectorAll(".pickable").length;
const louder = () => fireEvent.click(button("Bass の音量を上げる"));
const key = (name: string) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: name });
};
const songIs = (lfos: Lfo[], revision = 1) => {
  act(() => {
    external({ project: lfoSong(lfos), revision }, { op: "show" });
  });
};

const REMOVED: Partial<Record<Command["type"], Lfo[]>> = {
  lfo_remove: [HOLD],
  lfo_clear_target: [lfo({ targets: lfo().targets.slice(0, 1) }), HOLD],
};
/** 消す依頼には、1 つめの LFO かその先を消して答える。 */
function removing(request: Request, current: View) {
  const lfos = request.op === "dispatch" ? REMOVED[request.command.type] : undefined;
  return lfos === undefined ? chainApp(request, current) : { project: lfoSong(lfos), revision: current.revision + 1 };
}

beforeEach(() => {
  serve(view({ project: lfoSong() }));
  answering(removing);
});
async function opened() {
  const user = await renderApp();
  await openStrip();
  return user;
}

test("with Map on, pressing a knob of the track makes it a target and does not turn it", async () => {
  await opened();
  expect(pickable()).toBe(0);
  await press(MAP);
  // 押すつまみに場所を譲って、終えるボタンだけになる。
  expect(screen.queryByRole("list", { name: "Bass の LFO の一覧" })).toBeNull();
  expect(pickable()).toBeGreaterThan(2);
  louder();
  await settled();
  expect(dispatched()).toEqual([
    {
      type: "lfo_set_depth",
      track: { id: 10 },
      lfo: { id: 30 },
      target: { type: "track_mix", param: "volume_db" },
      depth: 0.1,
    },
  ]);
});

test("a knob this LFO moves already changes nothing, and the focus goes to its chip", async () => {
  await opened();
  await press(MAP);
  fireEvent.click(button("Bass のパンを上げる"));
  await settled();
  expect(requests()).toEqual([]);
  expect(document.activeElement).toBe(dial(PAN_DEPTH));
});

test.each([
  [
    "Escape",
    () => {
      key("Escape");
    },
  ],
  ["another track", () => press("Room のデバイスチェーン")],
  ["its own button", () => press("終える")],
] as const)("%s ends Map, and a knob is a knob again", async (_, end) => {
  await opened();
  await press(MAP);
  await Promise.resolve(end());
  await settled();
  expect(pickable()).toBe(0);
  louder();
  await settled();
  expect(dispatched().map(({ type }) => type)).toEqual(["track_set_mix"]);
});

test("Map and MIDI mapping end each other, and say so", async () => {
  await opened();
  await press(MAP);
  await press("音声の設定");
  await press("Map");
  await press("割り当てる");
  await settled();
  expect(pickable()).toBe(0);
  expect(screen.getByText(/LFO の Map は終えた。/u)).toBeTruthy();
  await press(MAP);
  await settled();
  expect(pickable()).toBeGreaterThan(0);
  expect(document.body.classList.contains("mapping")).toBe(false);
  expect(screen.getByText(/MIDI の割り当ては終えた。/u)).toBeTruthy();
});

test("the list adds the same targets without a pointer", async () => {
  const user = await opened();
  const list = screen.getByRole("combobox", { name: "LFO 1 の先を選ぶ" });
  await user.selectOptions(list, within(list).getByRole("option", { name: /Resonance/u }));
  await user.selectOptions(list, within(list).getByRole("option", { name: "● パン" }));
  await settled();
  expect(dispatched()).toMatchObject([{ type: "lfo_set_depth", target: { param: "resonance" }, depth: 0.1 }]);
  expect(document.activeElement).toBe(dial(PAN_DEPTH));
});

test("a drag sends one command, when it is let go; arrows share one gesture", async () => {
  await opened();
  down(dial(PAN_DEPTH), 100);
  move(dial(PAN_DEPTH), 110);
  move(dial(PAN_DEPTH), 120);
  expect(dial(PAN_DEPTH).getAttribute("aria-valuetext")).toBe("-30 %");
  expect(requests()).toEqual([]);
  up(dial(PAN_DEPTH), 120);
  await settled();
  expect(dispatched()).toMatchObject([{ type: "lfo_set_depth", depth: -0.3 }]);
  dial(PAN_DEPTH).focus();
  key("ArrowRight");
  key("ArrowRight");
  await settled();
  const [, first, second] = requests();
  expect(gestureKey()).toBeTruthy();
  expect(first).toMatchObject({ gesture: gestureKey() });
  expect(second).toMatchObject({ gesture: gestureKey() });
});

const CUTOFF_DEPTH = "LFO 1 が 4 Filter Cutoff を動かす量";
const UNMAP = "LFO 1 から パン を外す";
test.each([
  {
    how: "its button",
    held: () => button(UNMAP),
    remove: () => {
      fireEvent.click(button(UNMAP));
    },
    heir: MAP,
  },
  {
    how: "the Delete key",
    held: () => dial(PAN_DEPTH),
    remove: () => {
      key("Delete");
    },
    heir: MAP,
  },
  {
    how: "the CLI",
    held: () => dial(CUTOFF_DEPTH),
    remove: () => {
      songIs([lfo({ targets: lfo().targets.slice(1) }), HOLD]);
    },
    heir: PAN_DEPTH,
  },
])("a target that goes by $how leaves the focus on a neighbour", async ({ held, remove, heir }) => {
  await opened();
  held().focus();
  remove();
  await settled();
  expect(document.activeElement?.getAttribute("aria-label")).toBe(heir);
});

test("an LFO that is removed hands the focus to the next, and the last one to the add button", async () => {
  await opened();
  button("LFO 1 を消す").focus();
  await press("LFO 1 を消す");
  await settled();
  expect(document.activeElement?.closest(".lfo")).not.toBeNull();
  songIs([], 2);
  await settled();
  expect(document.activeElement).toBe(button("＋ LFO"));
});

test("at the limits the buttons are off, and say why", async () => {
  serve(view({ project: lfoSong(Array.from({ length: 8 }, (_, index) => lfo({ id: 30 + index }))) }));
  await opened();
  expect(button("＋ LFO").disabled).toBe(true);
  expect(button("＋ LFO").title).toBe("LFO は、トラック 1 つに 8 個まで");
});

test("the keyboard goes from Map to its end button and back, and to the row when no more fit", async () => {
  await opened();
  button(MAP).focus();
  await press(MAP);
  await settled();
  expect(document.activeElement).toBe(button("終える"));
  await press("終える");
  await settled();
  expect(document.activeElement).toBe(button(MAP));
  await press(MAP);
  await settled();
  const targets = Array.from({ length: 8 }, (_, to) => ({ target: { type: "send_level", to } as const, depth: 0.1 }));
  songIs([lfo({ targets }), HOLD]);
  await settled();
  expect(pickable()).toBe(0);
  expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "LFO 1 の形" }));
});
