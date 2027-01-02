import { expect, test } from "vitest";
import { eqDevice } from "../test/deviceFixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { fullChain, project, track, view } from "../test/fixtures";
import type { Project } from "../types";
import { commandsOf, type Action } from "./action";
import { crossBorder, nudgeDevice, nudgeParam, resetFocused } from "./chainKeys";
import type { Context, Focus } from "./keyPress";
import { chainKey, rackKey, type Owner } from "./owner";
import type { Direction } from "./trackCommands";

const { gain, crush } = fullChain();
const eq = eqDevice({ eq_bell1_hz: 1000, eq_bell1_db: 3 });
const song: Project = project({ tracks: [track({ devices: [...track().devices, eq] })] });

const at = (focus: Partial<Focus>): Context => ({
  state: { view: view({ project: song }), selected: null, lifted: null },
  focus: { area: "chain", field: null, note: null, local: [], ...focus },
});
const sent = (actions: readonly Action[]) => actions.flatMap((action) => commandsOf(action, song));

test("an arrow moves the focused dial: right and up are more", () => {
  const focus: Partial<Focus> = { owner: gain.id, params: ["gain_db"] };
  for (const [way, value] of [
    ["right", 1],
    ["up", 1],
    ["left", -1],
    ["down", -1],
  ] as const) {
    expect(sent(nudgeParam(way, false)(at(focus)))).toMatchObject([{ param: "gain_db", value }]);
  }
  expect(sent(nudgeParam("up", true)(at(focus)))).toMatchObject([{ value: 0.1 }]);
});

test("on an EQ handle left and right are the frequency, up and down the gain", () => {
  const focus: Partial<Focus> = { owner: eq.id, params: ["eq_bell1_hz", "eq_bell1_db"] };
  expect(sent(nudgeParam("right", false)(at(focus)))).toMatchObject([{ param: "eq_bell1_hz", value: 1120 }]);
  expect(sent(nudgeParam("down", false)(at(focus)))).toMatchObject([{ param: "eq_bell1_db", value: 2 }]);
});

test("delete puts every value of the focused dial back to its default, as one operation", () => {
  expect(resetFocused(at({ owner: eq.id, params: ["eq_bell1_hz", "eq_bell1_db"] }))).toHaveLength(1);
  expect(sent(resetFocused(at({ owner: eq.id, params: ["eq_bell1_hz", "eq_bell1_db"] })))).toMatchObject([
    { param: "eq_bell1_hz", value: 500 },
    { param: "eq_bell1_db", value: 0 },
  ]);
  expect(sent(resetFocused(at({ owner: 999, params: ["gain_db"] })))).toEqual([]);
});

test("command and an arrow move the focused device by one place", () => {
  expect(sent(nudgeDevice(-1)(at({ owner: crush.id })))).toMatchObject([{ type: "device_move", position: 2 }]);
  expect(sent(nudgeDevice(1)(at({ owner: crush.id })))).toMatchObject([{ position: 4 }]);
});

// 行き先を書かずに送れば、アプリが、いまのチェーンの外への移動を断る
// (crates/aoto-core/tests/rack_places.rs の a_move_that_names_no_chain_never_crosses_the_edge_of_a_rack)。
test("the arrows never say which chain a device goes to, so it cannot cross the edge of a rack", () => {
  for (const direction of [-1, 1] as const) {
    const [command, ...more] = sent(nudgeDevice(direction)(at({ owner: crush.id })));
    expect(more).toEqual([]);
    expect(command).toMatchObject({ type: "device_move" });
    expect(command).not.toHaveProperty("chain");
  }
});

test("shift, command and an arrow take the focused device into the chain of a rack", () => {
  const racked = project({
    tracks: [
      track({
        devices: [...track().devices, eq],
        racks: [rackOf(70, chainOfRack(71, [crush.id]), chainOfRack(72, [eq.id]))],
      }),
    ],
  });
  const crossed = (direction: Direction, owner: number) =>
    crossBorder(direction)(at({ owner })).flatMap((action) => commandsOf(action, racked));
  expect(crossed(-1, gain.id)).toMatchObject([{ type: "device_move", chain: { chain: { id: 72 } } }]);
  expect(crossed(-1, crush.id)).toMatchObject([{ type: "device_move", chain: "none" }]);
});

test("command and an arrow move the rack whose head is focused; its dials and chains do not", () => {
  const racked = project({ tracks: [track({ racks: [rackOf(70, chainOfRack(71, [crush.id]))] })] });
  const moved = (direction: Direction, owner: Owner) =>
    nudgeDevice(direction)(at({ owner })).flatMap((action) => commandsOf(action, racked));
  expect(moved(-1, rackKey(70))).toEqual([{ type: "rack_move", track: { id: 10 }, rack: { id: 70 }, position: 2 }]);
  expect(moved(1, rackKey(70))).toMatchObject([{ type: "rack_move", position: 4 }]);
  expect(moved(-1, rackKey(99))).toEqual([]);
  expect(moved(-1, chainKey(71))).toEqual([]);
  expect(crossBorder(-1)(at({ owner: rackKey(70) }))).toEqual([]);
});

test("without a focused dial or device nothing is sent", () => {
  expect(crossBorder(-1)(at({}))).toEqual([]);
  expect(nudgeParam("up", false)(at({ owner: gain.id }))).toEqual([]);
  expect(nudgeParam("up", false)(at({ params: ["gain_db"] }))).toEqual([]);
  expect(resetFocused(at({}))).toEqual([]);
  expect(nudgeDevice(-1)(at({}))).toEqual([]);
});
